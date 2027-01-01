//! Project-item Locate / Relink workflow. Native file chooser targets exactly
//! one path, probes off the UI thread, then commits one undoable reference edit.
use super::*;
use aetherflow_headless::media_relink::{self,Identity,OfflineItem,Proposal};
use std::sync::{Arc,atomic::{AtomicBool,Ordering},mpsc};
use std::time::{Instant,Duration};

struct Pending{
    session:u64,revision:u64,asset:String,cancel:Arc<AtomicBool>,
    receiver:mpsc::Receiver<Result<Proposal,String>>,
}
struct Confirm{session:u64,revision:u64,proposal:Proposal,accept_unverified:bool}
#[derive(Default)]
pub(super) struct State{
    pending:Option<Pending>,confirm:Option<Confirm>,
    cached:Option<(u64,u64,Instant,Vec<OfflineItem>)>,
}
impl State{
    pub(super) fn dialog_open(&self)->bool{self.confirm.is_some()}
    pub(super) fn offline(&self,id:&str)->bool{self.cached.as_ref().is_some_and(|(_,_,_,list)|list.iter().any(|item|item.id==id))}
}
impl Studio{
    pub(super) fn locate_project_media(&mut self,id:&str,ctx:&egui::Context){
        let snap=self.session.snapshot();
        let Some(item)=snap.document.assets.iter().find(|a|a.id==id).filter(|a|media_relink::eligible(a))else{
            self.status="Locate File is for ordinary linked footage, not generated text, mesh or procedural items".into();return;
        };
        if self.ux.media_relink.pending.is_some()||self.ux.media_relink.confirm.is_some(){
            self.status="Finish or cancel the current media relink first".into();return;
        }
        let mut dialog=rfd::FileDialog::new().set_title(format!("Locate media: {}",item.name));
        if let Some(path)=item.path.as_deref().map(std::path::Path::new){
            if let Some(parent)=path.parent().filter(|p|p.is_dir()){dialog=dialog.set_directory(parent);}
            if let Some(name)=path.file_name(){dialog=dialog.set_file_name(name.to_string_lossy());}
        }
        if let Some(path)=dialog.pick_file(){self.start_media_relink(id,path,ctx);}
    }
    pub(super) fn start_media_relink(&mut self,id:&str,path:std::path::PathBuf,ctx:&egui::Context){
        if self.ux.media_relink.pending.is_some()||self.ux.media_relink.confirm.is_some(){return;}
        if !self.flush_fields(){return;}
        self.playing=false;
        let snap=self.session.snapshot();
        let session=snap.session_id;let revision=snap.revision;
        let asset=id.to_string();let worker_asset=asset.clone();
        let cancel=Arc::new(AtomicBool::new(false));let worker_cancel=cancel.clone();
        let (tx,rx)=mpsc::channel();let wake=ctx.clone();
        let job=std::thread::Builder::new().name("media-relink-probe".into()).spawn(move||{
            let result=media_relink::prepare(&snap.document,&worker_asset,&path,&||worker_cancel.load(Ordering::Acquire)).map_err(|e|e.to_string());
            let _=tx.send(result);wake.request_repaint();
        });
        match job{
            Ok(_)=>{self.ux.media_relink.pending=Some(Pending{session,revision,asset,cancel,receiver:rx});self.status="Inspecting the selected media file; project unchanged".into();}
            Err(e)=>self.status=e.to_string(),
        }
    }
    pub(super) fn poll_media_relink(&mut self,ctx:&egui::Context){
        let Some(pending)=self.ux.media_relink.pending.take()else{return;};
        if self.session.session_id()!=pending.session||self.session.revision()!=pending.revision{
            pending.cancel.store(true,Ordering::Release);self.status="Media inspection discarded because the project changed; locate again".into();return;
        }
        match pending.receiver.try_recv(){
            Ok(Ok(proposal))=>{
                self.ux.media_relink.confirm=Some(Confirm{session:pending.session,revision:pending.revision,proposal,accept_unverified:false});
                self.status="Selected media inspected; review the relink confirmation".into();
            }
            Ok(Err(error))=>self.status=error,
            Err(mpsc::TryRecvError::Empty)=>{self.ux.media_relink.pending=Some(pending);ctx.request_repaint_after(Duration::from_millis(100));}
            Err(mpsc::TryRecvError::Disconnected)=>self.status="Media inspection stopped unexpectedly".into(),
        }
    }
    pub(super) fn media_relink_status(&mut self,ui:&mut egui::Ui,doc:&Document){
        let session=self.session.session_id();let revision=self.session.revision();
        if self.ux.media_relink.cached.as_ref().is_none_or(|(s,r,time,_)|*s!=session||*r!=revision||time.elapsed()>Duration::from_secs(2)){
            self.ux.media_relink.cached=Some((session,revision,Instant::now(),media_relink::offline_items(doc)));
        }
        if let Some(pending)=&self.ux.media_relink.pending{
            ui.horizontal(|ui|{
                ui.spinner();ui.label(format!("Checking {}",pending.asset));
                if ui.button("Cancel").clicked(){pending.cancel.store(true,Ordering::Release);}
            });
            if pending.cancel.load(Ordering::Acquire){self.ux.media_relink.pending=None;self.status="Media inspection cancelled; project unchanged".into();}
        }
        let list=self.ux.media_relink.cached.as_ref().map(|v|v.3.clone()).unwrap_or_default();
        if !list.is_empty(){
            egui::CollapsingHeader::new(egui::RichText::new(media_relink::offline_summary(&list)).color(Color32::LIGHT_RED))
                .id_salt("unavailable-media-list").default_open(true).show(ui,|ui|{
                egui::ScrollArea::vertical().max_height(160.).id_salt("offline-list").show(ui,|ui|{
                    for issue in list{
                        ui.push_id(&issue.id,|ui|{
                            ui.horizontal(|ui|{
                                if ui.selectable_label(self.project_selection==issue.id,&issue.name).on_hover_text(&issue.path).clicked(){self.project_selection=issue.id.clone();}
                                if doc.assets.iter().find(|a|a.id==issue.id).is_some_and(media_relink::eligible){
                                    if ui.small_button("Locate…").clicked(){self.locate_project_media(&issue.id,ui.ctx());}
                                }else{ui.small("Restore original file");}
                            });
                            ui.small(&issue.reason);
                        });
                    }
                });
            });
        }
        if let Some(item)=doc.assets.iter().find(|a|a.id==self.project_selection).filter(|a|media_relink::eligible(a)){
            let id=item.id.clone();
            if ui.button(if self.ux.media_relink.offline(&id){"Locate Missing File…"}else{"Relink File…"}).clicked(){self.locate_project_media(&id,ui.ctx());}
        }
    }
    pub(super) fn media_relink_dialog(&mut self,ctx:&egui::Context){
        let Some(mut c)=self.ux.media_relink.confirm.take()else{return;};
        if self.session.session_id()!=c.session||self.session.revision()!=c.revision{
            self.status="Relink confirmation expired because the project changed; locate again".into();return;
        }
        let mut accept=false;let mut cancel=false;
        let modal=egui::Modal::new(egui::Id::new("media-relink-confirm")).show(ctx,|ui|{
            ui.heading("Relink Project media");
            ui.label(format!("Project item: {}",c.proposal.old.name));
            ui.small(format!("Previously: {}",c.proposal.old.path.as_deref().unwrap_or("")));
            ui.small(format!("Selected: {}",c.proposal.candidate.path.as_deref().unwrap_or("")));
            ui.label(format!("{} · {} × {}",c.proposal.old.kind,c.proposal.candidate.size[0],c.proposal.candidate.size[1]));
            if let Some(duration)=c.proposal.candidate.duration{ui.label(format!("{duration:.3} s"));}
            if let Some(fps)=c.proposal.fps{ui.label(format!("Selected FPS: {fps:.3}"));}
            match c.proposal.identity{
                Identity::MatchingFingerprint=>{ui.colored_label(Color32::LIGHT_GREEN,"Existing source fingerprint matches selected content");}
                Identity::DifferentContent=>{ui.colored_label(Color32::LIGHT_RED,"Selected file has different contents from the original");}
                Identity::OriginalUnverified=>{ui.colored_label(Color32::from_rgb(237,162,105),"Original content identity could not be verified");}
            }
            ui.label("One Project item changes path; all compositions, layers, effects and source IDs remain intact. Neither file is deleted or copied.");
            for warning in &c.proposal.warnings{ui.small(warning);}
            if c.proposal.needs_identity_confirmation(){
                let confirm=ui.checkbox(&mut c.accept_unverified,"Use this selected file despite the unverified or different content");
                #[cfg(test)]
                ui.data_mut(|d|d.insert_temp(egui::Id::new("relink-test-confirm"),confirm.rect));
                #[cfg(not(test))]
                let _=confirm;
            }
            ui.horizontal(|ui|{
                let apply=ui.add_enabled(!c.proposal.needs_identity_confirmation()||c.accept_unverified,egui::Button::new("Relink File"));
                #[cfg(test)]
                ui.data_mut(|d|d.insert_temp(egui::Id::new("relink-test-apply"),apply.rect));
                accept=apply.clicked();cancel=ui.button("Cancel").clicked();
            });
        });
        if modal.should_close()||cancel{return;}
        if accept{
            let result=media_relink::commit(&self.session.snapshot().document,&c.proposal,c.accept_unverified);
            match result{
                Ok(next)=>{self.replace_project(next);self.ux.media_relink.cached=None;self.status="Source relinked; existing Project item and layers preserved".into();}
                Err(e)=>self.status=e.to_string(),
            }
        }else{self.ux.media_relink.confirm=Some(c);}
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn native_project_relink_confirmation_preserves_identity_and_undo(){
        let root=std::env::temp_dir().join(format!("afs-relink-ui-{}",std::process::id()));
        std::fs::create_dir_all(&root).unwrap();let root=root.canonicalize().unwrap();
        let old=root.join("old.png");let candidate=root.join("candidate.png");
        image::RgbaImage::from_pixel(12,8,image::Rgba([40,80,120,255])).save(&old).unwrap();
        image::RgbaImage::from_pixel(12,8,image::Rgba([120,80,40,255])).save(&candidate).unwrap();
        let mut doc=editor::blank();
        let item=aetherflow_headless::media::inspect_file_source(&old,"relink-ui".into()).unwrap().item;
        doc.assets.push(item);
        let l=&mut doc.composition_mut().layers[0];l.source=Some("relink-ui".into());l.size=[12.,8.];
        editor::feature(&mut doc,"project-items.v1");editor::feature(&mut doc,"media-sources.v1");
        doc.validate().unwrap();
        let (tx,_)=std::sync::mpsc::sync_channel(1);let (_,rx)=std::sync::mpsc::sync_channel(1);
        let mut studio=Studio::from_parts(tx,rx,root.clone());studio.show_splash=false;
        studio.session=aetherflow_headless::session::Session::new(doc.clone()).unwrap();
        studio.selected=doc.composition().layers[0].id.clone();studio.sync_fields();studio.project_selection="relink-ui".into();
        let ctx=egui::Context::default();studio.start_media_relink("relink-ui",candidate.clone(),&ctx);
        let deadline=Instant::now()+Duration::from_secs(10);
        while studio.ux.media_relink.pending.is_some()&&Instant::now()<deadline{
            studio.poll_media_relink(&ctx);std::thread::sleep(Duration::from_millis(5));
        }
        assert!(studio.ux.media_relink.confirm.is_some(),"{}",studio.status);
        assert_eq!(studio.session.snapshot().document,doc);
        let draw=|s:&mut Studio,events:Vec<egui::Event>|{
            let mut out=ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(980.,720.))),events,..Default::default()},|_|s.media_relink_dialog(&ctx));
            out.textures_delta.clear();
        };
        let click=|s:&mut Studio,id:&str|{
            let p=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new(id))).unwrap().center();
            for pressed in [true,false]{draw(s,vec![egui::Event::PointerMoved(p),egui::Event::PointerButton{pos:p,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::NONE}]);}
        };
        draw(&mut studio,vec![]);
        click(&mut studio,"relink-test-apply");assert_eq!(studio.session.snapshot().document,doc);
        click(&mut studio,"relink-test-confirm");click(&mut studio,"relink-test-apply");
        let fixed=studio.session.snapshot().document;
        assert_eq!(fixed.compositions,doc.compositions);
        assert_eq!(fixed.assets.iter().find(|a|a.id=="relink-ui").unwrap().path.as_deref(),Some(candidate.to_str().unwrap()));
        studio.history(false);assert_eq!(studio.session.snapshot().document,doc);
        studio.history(true);assert_eq!(studio.session.snapshot().document,fixed);
        assert!(candidate.is_file()&&old.is_file());let _=std::fs::remove_dir_all(root);
    }
}
