//! Authored typed Motion Math and bounded time-evaluated native signal trees.
//! Vectors are XYZ, not pixels or implicit transforms. Object sockets still
//! select per-channel authored units and apply the root signal's Mode.
use serde::{Deserialize,Serialize};
use crate::{animation_nodes::{Kind,Motion},workflows::{Node,Workflow,Link}};
pub const FEATURE:&str="motion-math.v1";
#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="camelCase")]
pub enum Dimension{Scalar,Vector}
#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="camelCase")]
pub enum Operator{Add,Subtract,Multiply,Divide}
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(untagged)]
pub enum Value{Scalar(f64),Vector([f64;3])}
impl Value{
    pub fn dimension(&self)->Dimension{match self{Self::Scalar(_)=>Dimension::Scalar,Self::Vector(_)=>Dimension::Vector}}
    fn finite(&self,limit:f64)->bool{match self{Self::Scalar(v)=>v.is_finite()&&v.abs()<=limit,Self::Vector(v)=>v.iter().all(|v|v.is_finite()&&v.abs()<=limit)}}
    pub fn valid(&self)->bool{self.finite(1e6)}
    pub fn binary(&self,op:Operator,b:&Self)->Option<Self>{
        let scalar=|a:f64,b:f64|{let v=match op{Operator::Add=>a+b,Operator::Subtract=>a-b,Operator::Multiply=>a*b,Operator::Divide=>if b.abs()<=1e-12{0.}else{a/b}};v.is_finite().then(||v.clamp(-1e12,1e12))};
        match(self,b){
            (Self::Scalar(a),Self::Scalar(b))=>Some(Self::Scalar(scalar(*a,*b)?)),
            _=>{let broadcast=|v:&Self|match v{Self::Scalar(v)=>[*v;3],Self::Vector(v)=>*v};let a=broadcast(self);let b=broadcast(b);Some(Self::Vector([scalar(a[0],b[0])?,scalar(a[1],b[1])?,scalar(a[2],b[2])?]))}
        }
    }
}
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(tag="kind",rename_all="camelCase",deny_unknown_fields)]
pub enum Settings{
    Value{value:f64},
    Vector{values:[f64;3]},
    Math{operator:Operator,output:Dimension,a:Value,b:Value},
}
impl Settings{
    pub fn defaults(kind:Kind)->Option<Self>{match kind{
        Kind::Value=>Some(Self::Value{value:1.}),
        Kind::Vector=>Some(Self::Vector{values:[1.;3]}),
        Kind::Math=>Some(Self::Math{operator:Operator::Multiply,output:Dimension::Scalar,a:Value::Scalar(1.),b:Value::Scalar(1.)}),
        _=>None}}
    pub fn kind(&self)->Kind{match self{Self::Value{..}=>Kind::Value,Self::Vector{..}=>Kind::Vector,Self::Math{..}=>Kind::Math}}
    pub fn output(&self)->Dimension{match self{Self::Value{..}=>Dimension::Scalar,Self::Vector{..}=>Dimension::Vector,Self::Math{output,..}=>*output}}
    pub fn valid(&self)->bool{match self{Self::Value{value}=>Value::Scalar(*value).valid(),Self::Vector{values}=>Value::Vector(*values).valid(),Self::Math{a,b,..}=>a.valid()&&b.valid()}}
}
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(tag="kind",rename_all="camelCase",deny_unknown_fields)]
pub enum Expression{
    Constant{value:Value},
    Generator{motion:Box<Motion>},
    Vector{components:[Box<Expression>;3]},
    Math{operator:Operator,a:Box<Expression>,b:Box<Expression>},
    Component{value:Box<Expression>,axis:u8},
    Unavailable{dimension:Dimension},
}
impl Expression{
    fn dimension_bounded(&self,depth:usize,budget:&mut usize)->Option<Dimension>{
        if depth>16||*budget==0{return None;}*budget-=1;
        match self{
            Self::Constant{value} if value.valid()=>Some(value.dimension()),
            Self::Generator{motion} if !motion.kind.math()&&motion.owner.is_none()&&motion.valid()=>Some(Dimension::Scalar),
            Self::Vector{components}=>{for c in components{if c.dimension_bounded(depth+1,budget)?!=Dimension::Scalar{return None;}}Some(Dimension::Vector)}
            Self::Math{a,b,..}=>{let a=a.dimension_bounded(depth+1,budget)?;let b=b.dimension_bounded(depth+1,budget)?;Some(if a==Dimension::Vector||b==Dimension::Vector{Dimension::Vector}else{Dimension::Scalar})}
            Self::Component{value,axis} if *axis<3&&value.dimension_bounded(depth+1,budget)?==Dimension::Vector=>Some(Dimension::Scalar),
            Self::Unavailable{dimension}=>Some(*dimension),
            _=>None
        }
    }
    pub fn dimension(&self)->Option<Dimension>{self.dimension_bounded(0,&mut 127)}
    pub fn unavailable(&self)->bool{match self{Self::Unavailable{..}=>true,Self::Vector{components}=>components.iter().any(|e|e.unavailable()),Self::Math{a,b,..}=>a.unavailable()||b.unavailable(),Self::Component{value,..}=>value.unavailable(),_=>false}}
    fn value_unchecked(&self,time:f64)->Option<Value>{
        match self{
            Self::Constant{value}=>Some(value.clone()),
            Self::Generator{motion}=>motion.signal(time).map(Value::Scalar),
            Self::Vector{components}=>{let scalar=|e:&Expression|match e.value_unchecked(time)?{Value::Scalar(v)=>Some(v),_=>None};Some(Value::Vector([scalar(&components[0])?,scalar(&components[1])?,scalar(&components[2])?]))}
            Self::Math{operator,a,b}=>a.value_unchecked(time)?.binary(*operator,&b.value_unchecked(time)?),
            Self::Component{value,axis}=>match value.value_unchecked(time)?{Value::Vector(v)=>v.get(*axis as usize).copied().map(Value::Scalar),_=>None},
            Self::Unavailable{..}=>None
        }
    }
    pub fn value(&self,time:f64)->Option<Value>{self.dimension()?;if !time.is_finite(){return None;}self.value_unchecked(time)}
}
pub fn scalar_port(p:&str)->bool{matches!(p,"Motion"|"Motion X"|"Motion Y"|"Motion Z")}
pub fn signal_port(p:&str)->bool{scalar_port(p)||p=="Motion Vector"}
pub fn scalar_input(p:&str)->bool{matches!(p,"Motion X Input"|"Motion Y Input"|"Motion Z Input")}
pub fn math_input(p:&str)->bool{matches!(p,"Motion A"|"Motion B")}
pub fn inputs(m:&Motion)->Vec<&'static str>{match m.kind{Kind::Math=>vec!["Motion A","Motion B"],Kind::Vector=>vec!["Motion X Input","Motion Y Input","Motion Z Input"],_=>vec![]}}
pub fn outputs(m:&Motion)->Vec<&'static str>{if m.math_settings.as_ref().is_some_and(|s|s.output()==Dimension::Vector){vec!["Motion Vector","Motion X","Motion Y","Motion Z"]}else{vec!["Motion"]}}
fn compile_inner(w:&Workflow,link:&Link,depth:usize,budget:&mut usize,path:&mut Vec<String>)->Result<Expression,String>{
    if depth>12||*budget==0||path.contains(&link.node){return Err("Motion Math branch is cyclic or exceeds bounded signal complexity".into());}*budget-=1;
    let n=w.nodes.iter().find(|n|n.id==link.node).ok_or("Missing Motion signal source")?;
    let m=n.motion.as_ref().ok_or("Expected a native Motion provider")?;
    if !m.valid()||m.expression.is_some()||m.owner.is_some(){return Err("Invalid authored Motion signal provider".into());}
    path.push(link.node.clone());
    let val=if !m.kind.math(){
        if link.port!="Motion"{return Err("Scalar Motion generator requires Motion output".into());}
        Expression::Generator{motion:Box::new(m.clone())}
    }else{
        let settings=m.math_settings.as_ref().ok_or("Missing Motion Math settings")?;
        let mut get=|i:usize,default:Value|->Result<Expression,String>{
            if let Some(l)=n.inputs.get(i).and_then(Option::as_ref){compile_inner(w,l,depth+1,budget,path)}else{Ok(Expression::Constant{value:default})}
        };
        let signal=match settings{
            Settings::Value{value}=>Expression::Constant{value:Value::Scalar(*value)},
            Settings::Vector{values}=>Expression::Vector{components:[Box::new(get(0,Value::Scalar(values[0]))?),Box::new(get(1,Value::Scalar(values[1]))?),Box::new(get(2,Value::Scalar(values[2]))?)]},
            Settings::Math{operator,a,b,..}=>Expression::Math{operator:*operator,a:Box::new(get(0,a.clone())?),b:Box::new(get(1,b.clone())?)},
        };
        if signal.dimension()!=Some(settings.output()){return Err("Motion Math signal type disagrees with selected Scalar/Vector output".into());}
        match (settings.output(),link.port.as_str()){
            (Dimension::Scalar,"Motion")|(Dimension::Vector,"Motion Vector")=>signal,
            (Dimension::Vector,"Motion X"|"Motion Y"|"Motion Z")=>Expression::Component{value:Box::new(signal),axis:match link.port.as_str(){"Motion X"=>0,"Motion Y"=>1,_=>2}},
            _=>return Err("Choose a matching scalar or vector Motion output".into())
        }
    };
    path.pop();
    if n.muted{Ok(Expression::Unavailable{dimension:val.dimension().ok_or("Invalid muted signal type")?})}else{Ok(val)}
}
pub fn expression(w:&Workflow,link:&Link)->Result<Expression,String>{
    let e=compile_inner(w,link,0,&mut 64,&mut vec![])?;
    e.dimension().ok_or("Invalid or oversized Motion Math signal")?;
    Ok(e)
}
pub fn validate_node(w:&Workflow,n:&Node)->Result<(),String>{
    let m=n.motion.as_ref().ok_or("Missing Motion Math settings")?;
    if !m.kind.math(){return Ok(());}
    let port=if m.math_settings.as_ref().is_some_and(|s|s.output()==Dimension::Vector){"Motion Vector"}else{"Motion"};
    expression(w,&Link{node:n.id.clone(),port:port.into()}).map(|_|())
}
pub fn provider(w:&Workflow,link:&Link)->Result<Option<Motion>,String>{
    let source=w.nodes.iter().find(|n|n.id==link.node).ok_or("Missing Motion source")?;
    let mut m=source.motion.clone().ok_or("Missing Motion settings")?;
    if source.muted{return Ok(None);}
    if !m.kind.math(){if link.port!="Motion"{return Err("Scalar channel requires Motion".into());}return Ok(Some(m));}
    let e=expression(w,link)?;
    if e.dimension()!=Some(Dimension::Scalar){return Err("Object channel needs a scalar Motion or X/Y/Z component".into());}
    if e.unavailable(){return Ok(None);}
    m.expression=Some(Box::new(e));Ok(Some(m))
}
