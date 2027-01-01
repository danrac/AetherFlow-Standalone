// Independent native row-ring proof. Global world/pixel/AA coordinates never
// change. Shade exactly once; each logical original 9×9 GI filter exactly once.
const BYTES_PER_PIXEL:u64=16;
pub const GUIDED_RADIUS:u32=4;
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct Span{pub y:u32,pub rows:u32}
impl Span{pub fn end(self)->u32{self.y+self.rows}}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Event { Shade(Span), Validate(Span), Filter(Span) }
#[derive(Debug)]
pub struct Plan{pub width:u32,pub height:u32,pub band_rows:u32,pub ring_rows:u32,pub events:Vec<Event>}
impl Plan{
 pub fn new(width:u32,height:u32,band_rows:u32)->Option<Self>{
  if width==0||height==0||band_rows==0||band_rows%8!=0{return None;}
  // At filter time the previous band, its four predecessor rows and
  // complete next band must coexist. Padding to 8 is conservative.
  let ring_rows=height.min(band_rows.checked_mul(2)?.checked_add(8)?);
  let mut events=Vec::new();let mut y=0;let mut preceding=None;
  while y<height{
   let shade=Span{y,rows:band_rows.min(height-y)};
   events.push(Event::Shade(shade));events.push(Event::Validate(shade));
   if let Some(p)=preceding{events.push(Event::Filter(p));}
   preceding=Some(shade);y=shade.end();
  }
  events.push(Event::Filter(preceding?));
  Some(Self{width,height,band_rows,ring_rows,events})
 }
 pub fn pixel_index(&self,x:u32,y:u32)->Option<u64>{
  if x>=self.width||y>=self.height{return None}
  Some(u64::from(y%self.ring_rows)*u64::from(self.width)+u64::from(x))
 }
 pub fn one_ring_bytes(&self)->Option<u64>{u64::from(self.width).checked_mul(u64::from(self.ring_rows))?.checked_mul(BYTES_PER_PIXEL)}
 pub fn ring_bytes(&self)->Option<u64>{self.one_ring_bytes()?.checked_mul(3)}
 pub fn native_output_bytes(&self)->Option<u64>{u64::from(self.width).checked_mul(u64::from(self.height))?.checked_mul(BYTES_PER_PIXEL)}
 pub fn staging_readback_bytes(&self)->Option<u64>{let row=u64::from(self.width).checked_mul(BYTES_PER_PIXEL)?.checked_add(255)?&!255;row.checked_mul(u64::from(self.height))}
}
/// Conservative explicit accounting; no omitted output texture, no fake
/// memory credit for source textures still retained by caller/cache. Distinct
/// prep/render/readback phase peaks are checked. Extra downstream canvas
/// bytes may be supplied by caller; no claiming free memory for hidden overlap.
#[derive(Clone,Copy,Debug)]
pub struct StaticBytes{
 pub packed_input:u64,pub resident_atlas:u64,pub retained_source_textures:u64,
 pub retained_ordered_bins:u64,pub retained_cameras:u64,pub background:u64,
 pub local_packet_extra:u64,pub downstream_canvas:u64,
}
impl StaticBytes{pub fn total(self)->Option<u64>{
 [self.packed_input,self.resident_atlas,self.retained_source_textures,self.retained_ordered_bins,self.retained_cameras,self.background,self.local_packet_extra,self.downstream_canvas].into_iter().try_fold(0u64,u64::checked_add)
}}
#[derive(Clone,Copy,Debug)]
pub struct Ledger{pub static_bytes:u64,pub output_texture:u64,pub ring_buffers:u64,pub wavefront_scratch:u64,pub requested_readback:u64,pub render_peak:u64,pub readback_peak:u64}
impl Ledger{
 pub fn new(p:&Plan,s:StaticBytes,scratch:u64,readback_requested:bool)->Option<Self>{
  let static_bytes=s.total()?;let output_texture=p.native_output_bytes()?;let ring_buffers=p.ring_bytes()?;
  let requested_readback=if readback_requested{p.staging_readback_bytes()?}else{0};
  let base=static_bytes.checked_add(output_texture)?.checked_add(ring_buffers)?;
  let render_peak=base.checked_add(scratch)?;
  // Scratch has completed and been dropped before boundary readback. Ring
  // buffers persist in scene resources; keep them counted conservatively.
  let readback_peak=base.checked_add(requested_readback)?;
  Some(Self{static_bytes,output_texture,ring_buffers,wavefront_scratch:scratch,requested_readback,render_peak,readback_peak})
 }
 pub fn admitted(self,budget:u64,storage_binding_limit:u64,buffer_limit:u64,p:&Plan)->bool{
  self.render_peak<=budget&&self.readback_peak<=budget&&p.one_ring_bytes().is_some_and(|b|b<=storage_binding_limit&&b<=buffer_limit)&&self.requested_readback<=buffer_limit
 }
}
#[cfg(test)]
mod tests{
 use super::*;
 #[test]fn ring_ownership_exact_once_and_complete_original_halo(){
  for w in [1u32,17,67,1280,3840,8192]{for h in [1u32,7,8,15,95,96,97,191,192,193,199,200,201,2160,8192]{for b in [8u32,16,32,64,96,128]{
   let p=Plan::new(w,h,b).unwrap();let mut slots=vec![None;p.ring_rows as usize];let mut shade=vec![0u8;h as usize];let mut filter=vec![0u8;h as usize];let mut valid=vec![false;h as usize];
   for e in p.events.iter().copied(){match e{
    Event::Shade(s)=>{for y in s.y..s.end(){let i=(y%p.ring_rows)as usize;if let Some(old)=slots[i]{assert_eq!(filter[old as usize],1,"overwrite unfiltered row");}
     slots[i]=Some(y);shade[y as usize]+=1;assert!(p.pixel_index(w-1,y).unwrap()<u64::from(w)*u64::from(p.ring_rows));}},
    Event::Validate(s)=>{for y in s.y..s.end(){assert_eq!(slots[(y%p.ring_rows)as usize],Some(y));valid[y as usize]=true;}},
    Event::Filter(s)=>{for y in s.y..s.end(){for q in y.saturating_sub(GUIDED_RADIUS)..=y.saturating_add(GUIDED_RADIUS).min(h-1){assert_eq!(slots[(q%p.ring_rows)as usize],Some(q),"missing original halo y={y} q={q}");assert!(valid[q as usize],"never filter unvalidated output");}
     filter[y as usize]+=1;}},
   }}
   assert!(shade.into_iter().all(|n|n==1));assert!(filter.into_iter().all(|n|n==1));
  }}}
 }
 #[test]fn ledger_honors_peak_budget_and_overflow(){
  let p=Plan::new(3840,2160,96).unwrap();
  assert_eq!(p.ring_rows,200);assert_eq!(p.ring_bytes(),Some(36_864_000));assert_eq!(p.native_output_bytes(),Some(132_710_400));assert_eq!(p.staging_readback_bytes(),Some(132_710_400));
  let s=StaticBytes{packed_input:47_045_872,resident_atlas:222_144_096,retained_source_textures:222_144_096,retained_ordered_bins:0,retained_cameras:0,background:132_710_400,local_packet_extra:0,downstream_canvas:0};
  let x=Ledger::new(&p,s,43_057_424,true).unwrap();assert!(x.render_peak<1_073_741_824&&x.readback_peak<1_073_741_824);assert!(x.admitted(1_073_741_824,536_870_912,536_870_912,&p));assert!(!x.admitted(x.readback_peak-1,536_870_912,536_870_912,&p));
  let overflow=StaticBytes{packed_input:u64::MAX,..s};assert!(Ledger::new(&p,overflow,1,true).is_none());
 }
}
