//! Bounded row-major native 3D workgroup scheduling. No sample or pixel
//! arithmetic changes. Observed completed submission durations tune batch
//! size; conservative quality-derived ceiling remains in force.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(crate) struct Chunk {
    pub origin:[u32;2], // workgroups, not pixels
    pub extent:[u32;2],
}
impl Chunk {
    pub fn groups(self)->u32{self.extent[0]*self.extent[1]}
    pub fn pixel_offset(self)->[u32;2]{[self.origin[0]*8,self.origin[1]*8]}
}
pub(crate) struct Planner{
    cols:u32, rows:u32, x:u32, y:u32, limit:u32, next_limit:u32,target_seconds:f64,
    origin:[u32;2],
}
impl Planner{
    pub fn new(width:u32,height:u32,limit:u32)->Self{
        Self::with_target(width,height,limit,0.75)
    }
    pub fn responsive(width:u32,height:u32,limit:u32)->Self{
        let target=0.15;
        // Larger optical stripes keep native GPU occupancy. Aim for 150ms
        // measured completion, still one in-flight and bounded ceiling.
        let mut value=Self::with_target(width,height,limit,target);
        value.next_limit=value.limit.min(480);
        value
    }
    fn with_target(width:u32,height:u32,limit:u32,target_seconds:f64)->Self{
        let limit=limit.max(1);
        Self{cols:width.div_ceil(8),rows:height.div_ceil(8),x:0,y:0,limit,next_limit:limit.min(4),target_seconds,origin:[0,0]}
    }
    /// Plan only full-frame workgroups intersecting an explicitly bounded ROI.
    /// The caller retains the original full-frame camera, seed and tile IDs.
    /// Halo is in native pixels; only the user ROI is subsequently published.
    pub fn region(width:u32,height:u32,rect:[u32;4],halo:u32,limit:u32)->Option<Self>{
        Self::region_with_pacing(width,height,rect,halo,limit,false)
    }
    // Same exact original-coordinate partition; for qualified Preview-only
    // non-GI work use the existing 150ms measured responsive pacing and
    // 480-group initial bound. Never bypass the native submission fence.
    pub fn responsive_region(width:u32,height:u32,rect:[u32;4],halo:u32,limit:u32)->Option<Self>{
        Self::region_with_pacing(width,height,rect,halo,limit,true)
    }
    fn region_with_pacing(width:u32,height:u32,rect:[u32;4],halo:u32,limit:u32,responsive:bool)->Option<Self>{
        let [x0,y0,x1,y1]=rect;
        if x0>=x1||y0>=y1||x1>width||y1>height{return None;}
        let lo=[x0.saturating_sub(halo)/8,y0.saturating_sub(halo)/8];
        let hi=[x1.saturating_add(halo).min(width).div_ceil(8),y1.saturating_add(halo).min(height).div_ceil(8)];
        let mut p=if responsive{Self::responsive(0,0,limit)}else{Self::new(0,0,limit)};p.origin=lo;p.cols=hi[0]-lo[0];p.rows=hi[1]-lo[1];Some(p)
    }
    pub fn next(&mut self)->Option<Chunk>{
        if self.cols==0||self.y>=self.rows{return None;}
        let limit=self.next_limit.min(self.limit).max(1);
        // Full rows where possible, otherwise contiguous sub-row workgroups.
        // At most the admitted budget; each full-frame invocation exactly once.
        let (gx,gy)=if self.x==0&&limit>=self.cols {
            (self.cols,(limit/self.cols).min(self.rows-self.y))
        }else{((self.cols-self.x).min(limit),1)};
        let chunk=Chunk{origin:[self.origin[0]+self.x,self.origin[1]+self.y],extent:[gx,gy]};
        self.x+=gx;
        if self.x==self.cols{self.x=0;self.y+=gy;}
        Some(chunk)
    }
    pub fn completed(&mut self,chunk:Chunk,elapsed:std::time::Duration){
        // Only react to measured completed work. Growth at most 2x, target
        // configured target (750ms offline, 150ms responsive Preview); no
        // adaptive relaxation of the existing 30s queue fence.
        let seconds=elapsed.as_secs_f64().max(0.001);
        let desired=((chunk.groups() as f64)*self.target_seconds/seconds).floor() as u32;
        self.next_limit=desired.clamp(1,chunk.groups().saturating_mul(2).max(1)).min(self.limit);
    }
}
pub(crate) fn quality_ceiling(samples:u32,estimated_paths:u32)->u32{
    // Approximate scheduling workload, not a correctness or timeout promise:
    // complexity also depends on BVH traversal, material and visibility.
    // Keep difficult scenes especially small and never grow past this bound.
    (4096/samples.max(1).saturating_mul(estimated_paths.max(1))).clamp(1,256)
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn partition_covers_every_native_workgroup_once(){
        for (w,h) in [(1u32,1u32),(7,9),(56,38),(129,67),(1280,720),(3840,2160)]{
            for limit in [1,2,7,19,64,256]{
                let cols=w.div_ceil(8);let rows=h.div_ceil(8);
                let mut hits=vec![0u8;(cols*rows)as usize];
                let mut p=Planner::new(w,h,limit);let mut n=0;
                while let Some(c)=p.next(){
                    assert!(c.groups()<=limit);assert!(c.extent[0]>0&&c.extent[1]>0);
                    for y in c.origin[1]..c.origin[1]+c.extent[1]{for x in c.origin[0]..c.origin[0]+c.extent[0]{
                        assert!(x<cols&&y<rows);hits[(y*cols+x)as usize]+=1;
                    }}
                    let ms=if n%17==0{2100}else if n%3==0{190}else{20};
                    p.completed(c,std::time::Duration::from_millis(ms));n+=1;
                }
                assert!(hits.into_iter().all(|n|n==1));
            }
        }
    }
    #[test]fn responsive_planner_limits_next_work_after_slow_measured_chunk(){
        let mut p=Planner::responsive(1920,1080,128);
        let first=p.next().unwrap();assert_eq!(first.groups(),128);
        p.completed(first,std::time::Duration::from_millis(640));
        assert_eq!(p.next().unwrap().groups(),30);
    }
    #[test]fn native_region_dispatches_only_intersecting_original_groups(){
        for (w,h,rect,halo) in [(1921u32,1081u32,[951,310,999,346],4),(129,67,[0,0,1,1],4),(129,67,[125,65,129,67],4),(7,9,[0,0,7,9],0),(129,67,[21,17,39,35],0)]{
            for limit in [1,7,19,256]{
                let mut full=vec![0u8;(w.div_ceil(8)*h.div_ceil(8))as usize];
                let mut p=Planner::region(w,h,rect,halo,limit).unwrap();
                while let Some(c)=p.next(){assert!(c.groups()<=limit);for y in c.origin[1]..c.origin[1]+c.extent[1]{for x in c.origin[0]..c.origin[0]+c.extent[0]{full[(y*w.div_ceil(8)+x)as usize]+=1;}}p.completed(c,std::time::Duration::from_millis(15));}
                for y in 0..h.div_ceil(8){for x in 0..w.div_ceil(8){let needed=x>=rect[0].saturating_sub(halo)/8&&x<rect[2].saturating_add(halo).min(w).div_ceil(8)&&y>=rect[1].saturating_sub(halo)/8&&y<rect[3].saturating_add(halo).min(h).div_ceil(8);assert_eq!(full[(y*w.div_ceil(8)+x)as usize],u8::from(needed));}}
            }
        }
        assert!(Planner::region(100,100,[9,9,9,10],4,10).is_none());assert!(Planner::region(100,100,[9,9,101,10],0,10).is_none());
    }
    #[test]fn responsive_region_preserves_halo_bounds_and_adapts_on_completed_work(){
        let mut p=Planner::responsive_region(1920,1080,[0,720,1920,1080],4,2048).unwrap();
        let first=p.next().unwrap();assert_eq!(first.origin,[0,89]);assert_eq!(first.groups(),480);
        p.completed(first,std::time::Duration::from_millis(500));
        let second=p.next().unwrap();assert!(second.groups()<=144);assert_eq!(second.origin,[0,91]);
        let mut counts=vec![0u8;240*135];
        for c in [first,second].into_iter().chain(std::iter::from_fn(||p.next())){assert!(c.groups()<=2048);for y in c.origin[1]..c.origin[1]+c.extent[1]{for x in c.origin[0]..c.origin[0]+c.extent[0]{counts[(y*240+x)as usize]+=1;}}}
        for y in 0..135{for x in 0..240{assert_eq!(counts[(y*240+x)as usize],u8::from(y>=89));}}
    }
    #[test]fn heavy_quality_has_stricter_bound(){assert!(quality_ceiling(16,128)<quality_ceiling(4,128));assert_eq!(quality_ceiling(64,128),1);}
}
