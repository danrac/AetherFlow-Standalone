//! Source-only independently testable plan for resident, chunk-local
//! wavefront scratch. No frame pixels or geometry copied per chunk.
//! Not integrated into production Review54.
const WORKGROUP_EDGE:u32=8;
const PIXELS_PER_GROUP:u64=64;
const STATE_BYTES:u64=112;
const RAY_SLOT_BYTES:u64=32; // exact separate weight + radiance
const SUM_BYTES:u64=32; // reference and actual slots, reference removable later
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct Chunk {
    pub chunk_index:u32,
    pub origin_pixels:[u32;2], // global native viewport pixel origin
    pub groups:[u32;2],        // padded dispatched workgroups
    pub native_extent:[u32;2],// valid clipped full-frame pixels
    pub state_count:u32,      // includes padded invalid edge slots
    pub ray_tasks:u32,        // stable fixed original ray slots
}
impl Chunk{
    pub fn scratch_bytes(self,paths:u32)->u64{
        u64::from(self.state_count)*(STATE_BYTES+SUM_BYTES+RAY_SLOT_BYTES*u64::from(paths))
    }
    pub fn state_index(self,local_pixel:[u32;2],sample:u32,spatial:u32)->Option<u32>{
        let w=self.groups[0]*WORKGROUP_EDGE;let h=self.groups[1]*WORKGROUP_EDGE;
        if local_pixel[0]>=w||local_pixel[1]>=h||sample>=spatial{return None;}
        Some((local_pixel[1]*w+local_pixel[0])*spatial+sample)
    }
}
#[derive(Debug)]
pub struct Plan {
    width:u32,height:u32,spatial:u32,paths:u32,
    cols:u32,rows:u32,x:u32,y:u32,
    tile_groups:[u32;2],index:u32,pub scratch_bytes:u64,
}
impl Plan{
    pub fn new(width:u32,height:u32,spatial:u32,paths:u32,byte_budget:u64)->Option<Self>{
        if width==0||height==0||![1,4,16,64].contains(&spatial)||paths==0||paths>128{return None;}
        let per_state=STATE_BYTES.checked_add(SUM_BYTES)?.checked_add(RAY_SLOT_BYTES.checked_mul(u64::from(paths))?)?;
        let per_group=PIXELS_PER_GROUP.checked_mul(u64::from(spatial))?.checked_mul(per_state)?;
        let max_groups=(byte_budget/per_group).min(144) as u32;
        if max_groups==0{return None;}
        // Bounded desired 96x96-pixel tile; shrink for high AA/GI budgets.
        // One native 8x8 group minimum; refuse if even that cannot be admitted.
        let gx=max_groups.min(12);let gy=(max_groups/gx).min(12);
        let scratch_bytes=u64::from(gx*gy).checked_mul(per_group)?;
        let max_states=u64::from(gx*gy)*PIXELS_PER_GROUP*u64::from(spatial);
        let max_tasks=max_states.checked_mul(u64::from(paths))?;
        if max_states>u64::from(u32::MAX)||max_tasks>u64::from(u32::MAX){return None;}
        Some(Self{width,height,spatial,paths,cols:width.div_ceil(8),rows:height.div_ceil(8),x:0,y:0,tile_groups:[gx,gy],index:0,scratch_bytes})
    }
    pub fn band_rows(&self)->u32{self.tile_groups[1]*WORKGROUP_EDGE}
    pub fn next(&mut self)->Option<Chunk>{
        if self.y>=self.rows{return None;}
        let gx=self.tile_groups[0].min(self.cols-self.x);let gy=self.tile_groups[1].min(self.rows-self.y);
        let ox=self.x*WORKGROUP_EDGE;let oy=self.y*WORKGROUP_EDGE;
        let nw=(gx*WORKGROUP_EDGE).min(self.width-ox);let nh=(gy*WORKGROUP_EDGE).min(self.height-oy);
        let states=gx*gy*64*self.spatial;
        let c=Chunk{chunk_index:self.index,origin_pixels:[ox,oy],groups:[gx,gy],native_extent:[nw,nh],state_count:states,ray_tasks:states*self.paths};
        self.index+=1;self.x+=gx;
        if self.x==self.cols{self.x=0;self.y+=gy;}
        Some(c)
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn no_overlap_no_loss_with_fixed_scratch(){
        for (w,h) in [(1u32,1u32),(7,9),(32,32),(129,65),(1280,720),(3840,2160)]{
            for spatial in [1,4,16,64]{for paths in [1,32,128]{
                let budget=64*1024*1024;let mut p=Plan::new(w,h,spatial,paths,budget).unwrap();
                assert!(p.scratch_bytes<=budget);
                let mut counts=vec![0u8;(w*h) as usize];
                while let Some(c)=p.next(){
                    assert!(c.scratch_bytes(paths)<=p.scratch_bytes);
                    for y in 0..c.native_extent[1]{for x in 0..c.native_extent[0]{
                        let i=(c.origin_pixels[1]+y)*w+c.origin_pixels[0]+x;counts[i as usize]+=1;
                        assert!(c.state_index([x,y],spatial-1,spatial).unwrap()<c.state_count);
                    }}
                    assert_eq!(c.ray_tasks,c.state_count*paths);
                }
                assert!(counts.into_iter().all(|n|n==1));
            }}
        }
    }
    #[test]fn refuse_subgroup_memory_and_invalid_quality(){
        assert!(Plan::new(64,64,64,128,1000).is_none());
        assert!(Plan::new(64,64,3,32,64*1024*1024).is_none());
    }
}
