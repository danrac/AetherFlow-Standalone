// Isolated design prototype, not a linked or exposed feature.
// Stable equal-weight rendezvous selection. Uses persisted provider identity,
// never preview pixels, array ordinal, process RNG, or frame time.
#[derive(Clone, Copy, Debug)]
pub enum Domain { Geometry, Material }
fn push(h: &mut u64, bytes: &[u8]) {
    for b in (bytes.len() as u64).to_le_bytes().iter().chain(bytes) {
        *h = (*h ^ u64::from(*b)).wrapping_mul(0x100000001b3);
    }
}
fn mix(mut h: u64) -> u64 {
    h ^= h >> 30;
    h = h.wrapping_mul(0xbf58476d1ce4e5b9);
    h ^= h >> 27;
    h = h.wrapping_mul(0x94d049bb133111eb);
    h ^ (h >> 31)
}
fn score(domain: Domain, seed: u64, occurrence: &str, provider: &str) -> u64 {
    let mut h = 0xcbf29ce484222325;
    push(&mut h, match domain {Domain::Geometry => b"geometry/v1",Domain::Material => b"material/v1"});
    push(&mut h,&seed.to_le_bytes());
    push(&mut h,occurrence.as_bytes());
    push(&mut h,provider.as_bytes());
    mix(h)
}
pub fn choose<'a>(domain:Domain, seed:u64, occurrence:&str, providers:&[&'a str])->Option<&'a str>{
    providers.iter().copied().max_by_key(|p|(score(domain,seed,occurrence,p),*p))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn collections_assignments_are_stable_and_separate(){
        let old=["provider-a","provider-b","provider-c"];
        let reordered=["provider-c","provider-a","provider-b"];
        let extended=["provider-c","provider-d","provider-a","provider-b"];
        let removed=["provider-a","provider-c"];
        let mut counts=[0;3];
        let mut different=[0;2];
        let mut replaced=0;
        for i in 0..4096 {
            let id=format!("owner-instance-{i}");
            let base=choose(Domain::Geometry,52,&id,&old).unwrap();
            counts[old.iter().position(|p|*p==base).unwrap()]+=1;
            assert_eq!(Some(base),choose(Domain::Geometry,52,&id,&reordered));
            let ext=choose(Domain::Geometry,52,&id,&extended).unwrap();
            assert!(ext==base||ext=="provider-d");
            replaced+=usize::from(ext!=base);
            let rem=choose(Domain::Geometry,52,&id,&removed).unwrap();
            if base!="provider-b" {assert_eq!(rem,base)}
            different[0]+=usize::from(Some(base)!=choose(Domain::Material,52,&id,&old));
            different[1]+=usize::from(Some(base)!=choose(Domain::Geometry,53,&id,&old));
        }
        assert!(counts.into_iter().all(|n| (1100..1600).contains(&n)), "{counts:?}");
        assert!(different.into_iter().all(|n| (2500..3000).contains(&n)), "{different:?}");
        assert!((850..1200).contains(&replaced),"{replaced}");
        assert_eq!(None,choose(Domain::Geometry,52,"x",&[]));
    }
}
