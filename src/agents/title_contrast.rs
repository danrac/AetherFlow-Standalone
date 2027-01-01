//! Compare actual composited title pixels to the exact title-free backdrop.
//! Advisory design diagnostic; no stylistic repair or approval authority.
use serde::Serialize;
#[derive(Clone,Debug,Serialize)]
#[serde(rename_all="camelCase")]
pub struct Region{pub pixels:usize,pub median_contrast:f64,pub core_fraction_above_3:f64,pub boundary_fraction_above_3:f64,pub passes_heuristic:bool}
#[derive(Clone,Debug,Serialize)]
#[serde(rename_all="camelCase")]
pub struct Report{pub dark_background:Region,pub material_background:Region,pub all_regions_readable:bool}
fn lum(rgb:[u8;3])->f64{let c=rgb.map(|v|{let x=v as f64/255.;if x<=0.04045{x/12.92}else{((x+0.055)/1.055).powf(2.4)}});0.2126*c[0]+0.7152*c[1]+0.0722*c[2]}
fn ratio(a:f64,b:f64)->f64{(a.max(b)+0.05)/(a.min(b)+0.05)}
/// mask has positive interior coverage only (antialias fringes excluded).
/// The caller renders a glyph mask without material or effects, then the same
/// composition with title hidden and the actual proposed title rendered.
pub fn evaluate(width:usize,height:usize,mask:&[bool],actual:&[[u8;3]],backdrop:&[[u8;3]])->Result<Report,String>{
    let n=width.checked_mul(height).filter(|n|*n>0&&*n<=4096*4096).ok_or("Unsupported contrast raster extent")?;
    if [mask.len(),actual.len(),backdrop.len()].iter().any(|l|*l!=n){return Err("Contrast raster dimensions differ".into())}
    if !mask.iter().any(|m|*m){return Err("No title interior pixels available".into())}
    let al:Vec<_>=actual.iter().copied().map(lum).collect();let bl:Vec<_>=backdrop.iter().copied().map(lum).collect();
    let region=|dark:bool|{
        let mut values=Vec::new();let mut edge_total=0;let mut edge_pass=0;
        for i in 0..n{
            if !mask[i]||(bl[i]<0.02)!=dark{continue}
            values.push(ratio(al[i],bl[i]));
            let x=i%width;let y=i/width;
            let near_edge=x<1||y<1||x+1>=width||y+1>=height||!mask[i-1]||!mask[i+1]||!mask[i-width]||!mask[i+width];
            if near_edge{
                edge_total+=1;
                let mut high=ratio(al[i],bl[i])>=3.;
                // A visible opaque stroke immediately outside the glyph may
                // support readability even if the patterned fill is dark.
                for yy in y.saturating_sub(4)..=(y+4).min(height-1){
                    for xx in x.saturating_sub(4)..=(x+4).min(width-1){
                        let j=yy*width+xx;if (xx.abs_diff(x)+yy.abs_diff(y))<=4&&!mask[j]&&ratio(al[j],bl[j])>=3.&&(al[j]-bl[j]).abs()>0.025{high=true}
                    }
                }
                if high{edge_pass+=1}
            }
        }
        values.sort_by(f64::total_cmp);let count=values.len();let median=if count==0{0.}else{values[count/2]};
        let core=if count==0{1.}else{values.iter().filter(|v|**v>=3.).count() as f64/count as f64};
        let boundary=if edge_total==0{0.}else{edge_pass as f64/edge_total as f64};
        Region{pixels:count,median_contrast:median,core_fraction_above_3:core,boundary_fraction_above_3:boundary,passes_heuristic:count<16||core>=0.8||boundary>=0.85}
    };
    let dark_background=region(true);let material_background=region(false);let all_regions_readable=dark_background.passes_heuristic&&material_background.passes_heuristic;
    Ok(Report{dark_background,material_background,all_regions_readable})
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn rejects_dark_on_black_but_accepts_contrasting_outline(){
        let w=24;let h=24;let mut mask=vec![false;w*h];let backdrop=vec![[0;3];w*h];let mut bad=backdrop.clone();
        for y in 7..17{for x in 7..17{mask[y*w+x]=true;bad[y*w+x]=[28,24,22];}}
        let b=evaluate(w,h,&mask,&bad,&backdrop).unwrap();assert!(!b.all_regions_readable);assert!(b.dark_background.median_contrast<1.3);
        let mut outlined=bad;for y in 5..19{for x in 5..19{if !(7..17).contains(&x)||!(7..17).contains(&y){outlined[y*w+x]=[240,230,210];}}}
        let g=evaluate(w,h,&mask,&outlined,&backdrop).unwrap();assert!(g.all_regions_readable);assert!(g.dark_background.core_fraction_above_3<0.1);assert!(g.dark_background.boundary_fraction_above_3>=0.85);
    }
}
