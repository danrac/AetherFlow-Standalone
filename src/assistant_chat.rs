//! Deterministic panel adapter. Execution, permissions and transactions belong
//! to the existing agent Run and the Studio-owned live Host.
use crate::{
    agents::{Limits, Reasoner, Run, Status},
    capabilities::{
        dispatch::Grant,
        live::{Client, Host},
    },
    session::Session,
};
use serde_json::{json, Value};
use std::collections::VecDeque;

pub struct Demo {
    replies: VecDeque<Value>,
    ready: bool,
}
impl Reasoner for Demo {
    fn start(&mut self, _: Value) -> Result<(), String> {
        self.ready = true;
        Ok(())
    }
    fn poll(&mut self) -> Option<Result<Value, String>> {
        if !self.ready {
            return None;
        }
        self.ready = false;
        self.replies.pop_front().map(Ok)
    }
    fn cancel(&mut self) {
        self.ready = false;
        self.replies.clear();
    }
}
#[derive(Clone, Debug)]
pub struct Card {
    pub composition: String,
    pub composition_name: String,
    pub layer: String,
    pub before: String,
    pub proposed: String,
    pub revision: u64,
    pub summary: Value,
}
struct Active {
    run: Run<Demo>,
    client: Client,
    origin: (u64, u64),
    card: Card,
}
#[derive(Default)]
pub struct Controller {
    active: Option<Active>,
    pub message: String,
}
impl Controller {
    pub fn busy(&self) -> bool {
        self.active.is_some()
    }
    pub fn running(&self) -> bool {
        self.active
            .as_ref()
            .is_some_and(|a| a.run.status().running())
    }
    pub fn client(&self) -> Option<Client> {
        self.active.as_ref().map(|a| a.client.clone())
    }
    pub fn card(&self, host: &Host, session: &Session) -> Option<&Card> {
        let a = self.active.as_ref()?;
        let (preview, _) = a.run.proposal()?;
        (*a.run.status() == Status::AwaitingApproval
            && host.pending_is_current(session, a.client.id(), preview))
        .then_some(&a.card)
    }
    pub fn ticket(&self) -> Option<(u64, String)> {
        self.active.as_ref()?.run.proposal()
    }
    pub fn start(
        &mut self,
        host: &mut Host,
        session: &Session,
        composition: &str,
        layer: &str,
        name: &str,
    ) -> Result<(), String> {
        if self.busy() {
            return Err("Apply or discard the current proposal first".into());
        }
        if name.trim().is_empty() || name.len() > 120 || name.chars().any(char::is_control) {
            return Err("Enter a layer name of 1–120 bytes".into());
        }
        let comp = session
            .document()
            .compositions
            .iter()
            .find(|c| c.id == composition)
            .ok_or("Composition no longer exists")?;
        let selected = comp
            .layers
            .iter()
            .find(|l| l.id == layer)
            .ok_or("Select a layer in the target composition")?;
        if name == selected.name {
            return Err("The selected layer already has that name".into());
        }
        let card = Card {
            composition: composition.into(),
            composition_name: comp.name.clone(),
            layer: layer.into(),
            before: selected.name.clone(),
            proposed: name.into(),
            revision: session.revision(),
            summary: Value::Null,
        };
        let mut grant =
            Grant::read_only(session, &[composition.into()]).map_err(|e| e.to_string())?;
        grant
            .allow_layer_rename(session, composition, layer)
            .map_err(|e| e.to_string())?;
        let client = host.connect(session, grant).map_err(|e| e.to_string())?;
        let model = Demo { ready: false, replies: vec![
            json!({"kind":"call","intent":"Prepare the explicit demo rename","capability":"layer.rename","arguments":{"compositionId":composition,"layerId":layer,"name":name}}),
            json!({"kind":"call","intent":"Inspect prepared layer","capability":"layer.inspect","arguments":{"compositionId":composition,"layerId":layer}}),
            json!({"kind":"finish","summary":"Rename prepared; waiting for explicit approval"}),
        ].into() };
        let mut run = match Run::start(
            model,
            client.clone(),
            session,
            composition.into(),
            format!("Local deterministic demo: rename {layer} to {name}"),
            Limits::default(),
        ) {
            Ok(run) => run,
            Err(e) => {
                host.disconnect(client.id());
                return Err(e);
            }
        };
        run.require_prepared_edit();
        self.active = Some(Active {
            run,
            client,
            origin: (session.session_id(), session.revision()),
            card,
        });
        self.message = "Preparing Local demo · project unchanged".into();
        Ok(())
    }
    /// Host polling remains in Studio::poll_capabilities, never a second queue.
    pub fn poll(&mut self, host: &mut Host, session: &Session) {
        if self
            .active
            .as_ref()
            .is_some_and(|a| a.origin != (session.session_id(), session.revision()))
        {
            self.cancel(host);
            self.message = "Project or revision changed; proposal expired. Send again.".into();
            return;
        }
        let Some(a) = &mut self.active else {
            return;
        };
        a.run.poll(session);
        self.message = a.run.message().into();
        if let Some(summary) = host.pending_summary(session, a.client.id()) {
            a.card.summary = summary;
        }
        if !a.run.status().running() && *a.run.status() != Status::AwaitingApproval {
            let message = self.message.clone();
            self.cancel(host);
            self.message = message;
        }
    }
    pub fn apply(&mut self, host: &mut Host, session: &mut Session) -> Result<(), String> {
        let a = self.active.as_ref().ok_or("No pending proposal")?;
        let (preview, _) = a.run.proposal().ok_or("Preparation has not finished")?;
        if *a.run.status() != Status::AwaitingApproval
            || !host.pending_is_current(session, a.client.id(), preview)
        {
            return Err("Preview expired; prepare again".into());
        }
        host.approve(
            session,
            a.client.id(),
            preview,
            "Creative Assistant: rename layer",
        )
        .map_err(|e| e.to_string())?;
        self.cancel(host);
        self.message = "Applied once · Undo available in History".into();
        Ok(())
    }
    pub fn cancel(&mut self, host: &mut Host) {
        if let Some(mut a) = self.active.take() {
            a.run.cancel();
            host.discard(a.client.id());
            host.disconnect(a.client.id());
            self.message = "Discarded · no assistant changes applied".into();
        }
    }
}

/// Only newly authored messages carry an actual sender role. Legacy plain
/// strings stay neutral, including any coincidental "You:" prefix.
#[derive(Clone,Copy,Debug,PartialEq,Eq,serde::Serialize,serde::Deserialize)]
#[serde(rename_all="camelCase")]
pub enum MessageRole{User,Assistant,Status}
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Thread {
    pub name: String,
    pub draft: String,
    pub messages: Vec<String>,
    #[serde(default,skip_serializing_if="std::collections::BTreeMap::is_empty",rename="messageRoles")]
    pub message_roles: std::collections::BTreeMap<usize,MessageRole>,
}
impl Thread {
    pub fn role(&self,index:usize)->Option<MessageRole>{self.message_roles.get(&index).copied()}
    pub fn record(&mut self,text:String){self.record_message(text,None)}
    pub fn record_role(&mut self,text:String,role:MessageRole){self.record_message(text,Some(role))}
    fn record_message(&mut self,text:String,role:Option<MessageRole>){
        let index=self.messages.len();
        self.messages.push(text.chars().take(2048).collect());
        if let Some(role)=role{self.message_roles.insert(index,role);}
        if self.messages.len()>64{
            self.messages.remove(0);
            self.message_roles=std::mem::take(&mut self.message_roles).into_iter().filter_map(|(i,r)|i.checked_sub(1).map(|i|(i,r))).collect();
        }
    }
}

#[cfg(test)]
#[test]
fn explicit_chat_roles_roundtrip_eviction_and_legacy_neutral(){
    let mut t:Thread=serde_json::from_value(serde_json::json!({"name":"Old","draft":"","messages":["You: an older untyped string"]})).unwrap();
    assert_eq!(t.role(0),None);
    t.record_role("My actual prompt".into(),MessageRole::User);
    t.record_role("Actual response".into(),MessageRole::Assistant);
    t.record_role("Work done".into(),MessageRole::Status);
    let bytes=serde_json::to_vec(&t).unwrap();let loaded:Thread=serde_json::from_slice(&bytes).unwrap();
    assert_eq!(loaded.messages,t.messages);assert_eq!(loaded.role(0),None);assert_eq!(loaded.role(1),Some(MessageRole::User));assert_eq!(loaded.role(2),Some(MessageRole::Assistant));assert_eq!(loaded.role(3),Some(MessageRole::Status));
    for i in 0..61{t.record_role(i.to_string(),MessageRole::Status);}
    assert_eq!(t.messages.len(),64);assert_eq!(t.messages[0],"My actual prompt");assert_eq!(t.role(0),Some(MessageRole::User));assert_eq!(t.role(1),Some(MessageRole::Assistant));assert_eq!(t.role(63),Some(MessageRole::Status));
}
