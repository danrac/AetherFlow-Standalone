//! Fixed step deterministic bead motion and swept contact. All optical
//! sampling, water surface reconstruction and compositing run on the GPU.
use crate::{error, Result};
use std::{collections::VecDeque, sync::Mutex};
fn fail(msg: &str) -> crate::Error {
    error("RAIN_LIMIT", "rain_glass", msg)
}
const DT: f32 = 1. / 48.;
#[derive(Clone, Copy, Debug)]
struct Drop {
    x: f32,
    y: f32,
    old: [f32; 2],
    r: f32,
    speed: f32,
    moving: bool,
    drift: f32,
    phase: f32,
    shape: f32,
    respawn: u32,
    load:f32,
}
#[derive(Clone, Copy)]
struct Wake {
    points: [f32; 4],
    r: f32,
    birth: u32,
    source:f32,
    speed: f32,
}
struct State {
    key: Vec<u32>,
    drops: Vec<Drop>,
    film: VecDeque<Wake>,
    tick: u32,
    rand: u32,
    size: [f32; 2],
}
static LAST: Mutex<Option<State>> = Mutex::new(None);
fn random(s: &mut u32) -> f32 {
    *s = s.wrapping_mul(1664525).wrapping_add(1013904223);
    (*s >> 8) as f32 / 16777216.
}
fn spawn(seed: &mut u32, p: &[f32], size: [f32; 2], initial: bool) -> Drop {
    let mut rnd = || random(seed);
    let moving = rnd() < p[9];
    let k = rnd();
    let r = p[7] + (p[8] - p[7]) * if moving { 0.3 + 0.7 * k } else { k * k * k };
    let speed = if moving {
        p[10] * (p[25] + (1. - p[25]) * rnd())
    } else {
        0.
    };
    let (w, h) = (size[0], size[1]);
    let mut x = rnd() * w;
    let mut y = rnd() * h;
    if moving && !initial {
        let (s, c) = p[11].to_radians().sin_cos();
        if rnd() * (s.abs() * h + c.abs() * w) < s.abs() * h {
            x = if s > 0. { -r } else { w + r }
        } else {
            y = if c > 0. { -r } else { h + r }
        }
    }
    let phase=rnd()*std::f32::consts::TAU;
    Drop {
        x,
        y,
        old: [x, y],
        r,
        moving,
        speed,
        phase, shape:phase,
        drift: 0.,
        respawn: 0, load:0.,
    }
}
// Distance between centers at closest simultaneous point of this tick.
fn contact(a: Drop, b: Drop, k: f32) -> bool {
    let x = a.old[0] - b.old[0];
    let y = a.old[1] - b.old[1];
    let u = a.x - b.x - x;
    let v = a.y - b.y - y;
    let t = (-(x * u + y * v) / (u * u + v * v).max(1e-7)).clamp(0., 1.);
    (x + t * u).powi(2) + (y + t * v).powi(2) <= ((a.r + b.r) * (0.72 + 0.28 * k)).powi(2)
}
fn merge(a: Drop, b: Drop, p: &[f32]) -> Drop {
    let (da, db) = (a.r.powi(3), b.r.powi(3));
    let f = db / (da + db);
    let mut out = if a.speed >= b.speed { a } else { b };
    out.r = (da + db).cbrt();
    out.x = a.x + f * (b.x - a.x);
    out.y = a.y + f * (b.y - a.y);
    let (s, c) = p[11].to_radians().sin_cos();
    let turn = ((b.x - a.x) * c - (b.y - a.y) * s) * f * (1. - f);
    out.drift += turn * p[24] * 4.;
    out.speed = (a.speed.max(b.speed) * (1. + p[24] * 0.44 * (f * (1. - f)).sqrt())).min(p[10]);
    out.moving = true;
    out.load=(a.load.max(b.load)+p[36]*0.85*(f*(1.-f)).sqrt()).min(1.);
    out
}
impl State {
    fn new(key: Vec<u32>, p: &[f32], size: [f32; 2]) -> Self {
        let mut rand = p[4] as u32;
        let count = (size[0] * size[1] * p[5] / (2.15 * p[8]).max(4.).powi(2)).round() as usize;
        let drops = (0..count.min(1800))
            .map(|_| spawn(&mut rand, p, size, true))
            .collect();
        Self {
            key,
            rand,
            drops,
            film: VecDeque::new(),
            tick: 0,
            size,
        }
    }
    fn step(&mut self, p: &[f32]) {
        self.tick += 1;
        let (s, c) = p[11].to_radians().sin_cos();
        let mut shift = 0f32;
        let mut maxr = 0f32;
        // Bin the previous film in gravity coordinates. An incoming head
        // follows the wet channel ahead of it, never its own past samples.
        let coupling=p[36]*p[24];
        let cell=(2.5*p[8]).max(8.);
        let mut bins=std::collections::HashMap::<(i32,i32),Vec<(f32,f32,f32,f32)>>::new();
        let key=|x:f32,y:f32| ((x/cell).floor() as i32,(y/cell).floor() as i32);
        if coupling>0. {
            for w in &self.film {
                let age=(self.tick-w.birth) as f32*DT;
                let life=p[27].min(p[12]/w.speed.max(0.01));
                if age>=life {continue;}
                let [_,_,x,y]=w.points;
                let t=x*c-y*s;
                let u=x*s+y*c;
                let radius=w.r*p[35]*(1.-age/life).sqrt()*(-age*p[28]).exp();
                bins.entry(key(t,u)).or_default().push((t,u,radius,w.source));
            }
        }
        for d in &mut self.drops {
            if d.r == 0. {
                if d.respawn > self.tick {
                    continue;
                }
                *d = spawn(&mut self.rand, p, self.size, false);
            }
            d.old = [d.x, d.y];
            maxr = maxr.max(d.r);
            if !d.moving {
                continue;
            }
            d.speed = (d.speed + DT * p[29] * (d.r / p[8]).min(2.)).min(p[10]);
            d.phase += DT * (3. + d.speed * 0.018);
            d.drift *= 0.9;
            let v = d.speed * DT;
            let mut dx =
                (d.phase.sin() + 0.34 * (2.3 * d.phase).sin()) * p[13] * v * 0.28 + DT * d.drift;
            if coupling>0. && v>0. {
                let t=d.x*c-d.y*s;
                let u=d.x*s+d.y*c+v;
                let (i,j)=key(t,u);
                let mut pull=0.;
                let mut weight=0.;
                for x in i-1..=i+1 {for y in j-1..=j+1 {
                    if let Some(wet)=bins.get(&(x,y)){
                        for &(l,h,r,owner) in wet.iter().rev().take(192) {
                            if owner==d.shape || r<0.2 || h<u-v || h>u+d.r {continue;}
                            let reach=(d.r*1.25+r*1.6).min(cell);
                            let w=(1.-(l-t).abs()/reach).max(0.)*(r/d.r).min(1.);
                            pull+=(l-t)*w;
                            weight+=w;
                        }
                    }
                }}
                d.load*=0.975;
                if weight>0. {
                    let adhesion=coupling*(weight*2.5).min(1.);
                    dx=dx*(1.-0.85*adhesion)+adhesion*(pull/weight*0.28).clamp(-v*0.70,v*0.70);
                    d.load=(d.load+adhesion*0.12).min(1.);
                    d.speed=(d.speed+adhesion*v*0.35).min(p[10]);
                }
            }
            d.x += s * v + c * dx;
            d.y += c * v - s * dx;
            shift = shift.max(v + dx.abs());
            if p[12] > 0. && p[14] > 0. && p[26] > 0. && v > 0. {
                self.film.push_back(Wake {
                    points: [d.old[0], d.old[1], d.x, d.y],
                    source:d.shape, r: d.r * (1.+0.48*d.load)*p[14] * (1. + 0.13 * (d.phase * 3.).sin() + p[34]*(0.46*(d.phase*1.65).sin()+0.33*d.shape.cos())),
                    birth: self.tick,
                    speed: d.speed,
                });
            }
            if d.x < -d.r - 1.
                || d.x > self.size[0] + d.r + 1.
                || d.y < -d.r - 1.
                || d.y > self.size[1] + d.r + 1.
            {
                d.r = 0.;
                d.respawn = self.tick + 1;
            }
        }
        while self
            .film
            .front()
            .is_some_and(|w| (self.tick - w.birth) as f32 * DT >= p[27])
        {
            self.film.pop_front();
        }
        if p[24] <= 0. {
            return;
        }
        let mut order: Vec<usize> = (0..self.drops.len())
            .filter(|&i| self.drops[i].r > 0.)
            .collect();
        order
            .sort_unstable_by(|&i, &j| self.drops[i].x.total_cmp(&self.drops[j].x).then(i.cmp(&j)));
        for (slot, &i) in order.iter().enumerate() {
            let a = self.drops[i];
            if a.r == 0. {
                continue;
            }
            for &j in &order[slot + 1..] {
                let b = self.drops[j];
                if b.r == 0. {
                    continue;
                }
                if b.x - a.x > 2. * (maxr + shift) {
                    break;
                }
                if !(a.moving || b.moving) || !contact(a, b, p[24]) {
                    continue;
                }
                let out = merge(a, b, p);
                #[cfg(test)]
                if std::env::var_os("GLASS_MERGES").is_some()
                    && true
                    && out.r > 10.
                    && a.r.min(b.r) > 4.
                {
                    println!("merge tick {} at {:.1},{:.1} radii {:.3}+{:.3} -> {:.3} speed {:.2}+{:.2} -> {:.2}",self.tick,out.x,out.y,a.r,b.r,out.r,a.speed,b.speed,out.speed);
                }
                // Join both deposited ends to the new center even if the
                // contact moved sideways by more than the wet radius.
                if coupling>0. && p[12]>0. && p[14]>0. && p[26]>0. {
                    for parent in [a,b] {
                        if !parent.moving {continue;}
                        self.film.push_back(Wake{points:[parent.x,parent.y,out.x,out.y],
                            r:parent.r*p[14]*(1.+coupling*0.6),birth:self.tick,
                            speed:out.speed,source:out.shape});
                    }
                }
                self.drops[i] = out;
                self.drops[j].r = 0.;
                self.drops[j].respawn = self.tick + 96 + (random(&mut self.rand) * 160.) as u32;
                break;
            }
        }
    }
}
pub(crate) fn packet(
    p: &[f32],
    size: [u32; 2],
    extent: [u32; 2],
    time: f64,
    cancel: &dyn Fn() -> bool,
) -> Result<Vec<f32>> {
    let tick = ((time + p[30] as f64) * 48.).round().max(0.) as u32;
    if tick > 48 * 180 {
        return Err(fail(
            "Glass prototype supports three minutes including pre-roll",
        ));
    }
    let mut key = size.to_vec();
    key.extend(
        [
            4, 5, 7, 8, 9, 10, 11, 12, 13, 14, 24, 25, 26, 27, 28, 29, 30, 34, 35, 36,
        ]
        .map(|i| p[i].to_bits()),
    );
    let mut lock = LAST.lock().map_err(|_| fail("Flow state unavailable"))?;
    if lock.as_ref().is_none_or(|s| s.key != key || tick < s.tick) {
        *lock = Some(State::new(key, p, size.map(|v| v as f32)))
    }
    let state = lock.as_mut().unwrap();
    while state.tick < tick {
        crate::render::check_cancelled(cancel)?;
        state.step(p);
        if state.film.len() > 120000 {
            return Err(fail("Reduce droplet count or wet trail persistence"));
        }
    }
    let w = extent[0].div_ceil(24);
    let h = extent[1].div_ceil(24);
    if w * h > 200_000 {
        return Err(fail("Glass surface exceeds tile budget"));
    }
    let mut tiles = vec![Vec::<[f32; 8]>::new(); (w * h) as usize];
    let scale = extent[0] as f32 / size[0] as f32;
    let mut records = 0usize;
    let mut insert = |q: [f32; 4], r: f32, depth: f32, head: f32, shape:f32| -> Result<()> {
        let [x, y, z, t] = q.map(|x| x * scale);
        let radius = (r * scale).max(0.45);
        let bound=if head>0. {radius*2.55} else {radius*(1.+0.68*p[36])};
        let low = |a: f32| (a - bound - 1.).max(0.) as u32 / 24;
        let high = |a: f32| (a + bound + 1.).max(0.) as u32 / 24;
        for j in low(y.min(t))..=high(y.max(t)).min(h - 1) {
            for i in low(x.min(z))..=high(x.max(z)).min(w - 1) {
                let tile = &mut tiles[(j * w + i) as usize];
                if records >= 850000 || tile.len() >= 768 {
                    return Err(fail("Reduce glass density, speed or trail persistence"));
                }
                tile.push([x, y, z, t, radius, depth, head, shape]);
                records += 1;
            }
        }
        Ok(())
    };
    for wake in &state.film {
        let age = (tick - wake.birth) as f32 * DT;
        let life = p[27].min(p[12] / wake.speed.max(0.01));
        if age >= life {
            continue;
        }
        let fade = (1. - age / life).sqrt() * (-p[28] * age).exp();
        // Contact width is set at deposition. Capillary spread builds
        // behind the moving drop before evaporation wins out.
        let spread = 1. + (p[35] - 1.) * (1. - (-age * 13.).exp());
        insert(wake.points, wake.r * fade.sqrt()*spread, fade * p[26], 0.,0.)?;
    }
    let (s, c) = p[11].to_radians().sin_cos();
    for d in state.drops.iter().filter(|d| d.r > 0.) {
        let k = (d.speed * 0.004).min(1.) * d.r;
        insert([d.x, d.y, d.x - s * k, d.y - c * k], d.r, 1., 1., d.shape)?;
    }
    let mut buf = vec![0f32; tiles.len() * 4];
    for (i, tile) in tiles.iter().enumerate() {
        buf[i * 4] = (buf.len() / 4) as f32;
        buf[i * 4 + 1] = tile.len() as f32;
        for r in tile {
            buf.extend_from_slice(r);
        }
    }
    Ok(buf)
}
#[cfg(test)]
mod tests{
 use super::*;
 #[test]
 fn swept_volume_contact(){
 let mut p=crate::rain_glass::CONTROLS.iter().map(|row|row.2 as f32).collect::<Vec<_>>();
 p[10]=600.;
 let mut seed=70;
 let mut a=spawn(&mut seed,&p,[512.,256.],true);
 a.old=[130.,0.];a.x=130.;a.y=32.;a.r=6.;a.speed=300.;a.moving=true;
 let mut b=a;b.old=[131.,16.];b.x=131.;b.y=16.;b.speed=0.;b.moving=false;b.r=4.;
 assert!(contact(a,b,1.));
 let c=merge(a,b,&p);assert!(c.speed>a.speed);assert!((c.r.powi(3)-280.).abs()<0.001);
 }
 #[test]
 #[ignore="CPU trace of actual editable test file"]
 fn trace_review(){
 let doc=crate::storage::open(std::path::Path::new(&std::env::var("GLASS_TRACE").unwrap())).unwrap();
 let effect=&doc.composition().layers[0].effects[0];
 let p=crate::rain_glass::CONTROLS.iter().map(|r|effect.params.get(r.0).copied().unwrap_or(r.2) as f32).collect::<Vec<_>>();
 let mut state=State::new(vec![],&p,[960.,540.]);println!("preroll {}",p[30]);
 for _ in 0..210{state.step(&p);}
 }
}
