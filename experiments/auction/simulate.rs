mod quick;
use quick::Resolution; use std::time::Duration;
fn main(){
  let traces:Vec<Vec<f64>>=std::env::args().skip(1).map(|p|std::fs::read_to_string(p).unwrap().lines().filter_map(|l|{let d:serde_json::Value=serde_json::from_str(l).ok()?; if d["way"]=="whole"&&d["frame"].as_u64()?>=5 {d["ms"].as_f64()} else {None}}).collect()).collect();
  let err=|s:f32|{let p=[(0.5,116.),(0.6,82.),(0.7,62.),(0.8,50.),(0.9,43.),(1.0,0.)]; let s=s as f64; if s>0.97{return 0.0} if s>0.9{return 42.0} let mut e=116.;for w in p.windows(2){if s>=w[0].0-0.001{e=w[0].1+(w[1].1-w[0].1)*(s-w[0].0)/0.1; if w[1].0==1.0{e=43.}}} e};
  println!("{:>5} {:>6} | {:^30} | {:^30}","saves","budget","pixels: late% mistake changes","effects first");
  for saves in [0.04,0.11,0.2,0.3]{ for budget in [0.9,1.1,1.3]{
    let mut out=vec![];
    for sparing in [false,true]{
      let (mut n,mut late,mut e,mut ch)=(0u32,0u32,0.0,0u32); let mut r=7u64;
      for t in &traces{ let mut m=t.clone(); m.sort_by(f64::total_cmp); let b=m[m.len()/2]*budget;
        for seed in 0..10{ r=r.wrapping_add(seed*977);
        let mut it=if sparing{Resolution::sparing()}else{Resolution::default()};
        for i in 0..(t.len()-1)*4{ let k=i/4; let q=(i%4) as f64/4.; let whole=t[k]*(1.-q)+t[k+1]*q;
          r=r.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); let u=(r>>40) as f64/16777216.0; let noise=0.97+0.06*u+ if u>0.99{0.15}else{0.};
          let (s,sp)=(it.share(1.0),it.spares()); let p=(s*s) as f64;
          let kept=0.35+0.65*p+ if s<1.0{0.05}else{0.}; let time=whole*noise*(kept - if sp{saves*p}else{0.});
          if i>=30{n+=1; late+=(time>b) as u32; e+=err(s)+ if sp{if s<1.0{2.}else{6.}}else{0.};}
          it.note(Duration::from_secs_f64(time/1000.),Duration::from_secs_f64(b/1000.),1.0);
          ch+=((it.share(1.0),it.spares())!=(s,sp)) as u32; } } }
      out.push((100.*late as f64/n as f64,e/n as f64,1000.*ch as f64/n as f64)); }
    println!("{saves:>5} {budget:>6} | {:8.2} {:8.1} {:8.1}/1000 | {:8.2} {:8.1} {:8.1}/1000",out[0].0,out[0].1,out[0].2,out[1].0,out[1].1,out[1].2);
  }}
}
