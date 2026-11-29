export function countryAt(outlines, lat, lon) {
  const contains=(latitude,longitude)=>{
    const inRing=ring=>{
      let inside=false;
      for(let i=0,j=ring.length-1;i<ring.length;j=i++){
        const [x,y]=ring[i], [u,v]=ring[j];
        if((y>latitude)!==(v>latitude) && longitude<(u-x)*(latitude-y)/(v-y)+x)inside=!inside;
      }
      return inside;
    };
    return Object.entries(outlines).filter(([,polygons])=>polygons.some(rings=>inRing(rings[0])&&!rings.slice(1).some(inRing))).map(([code])=>code);
  };
  const exact=contains(lat,lon);
  if(exact.length===1)return exact[0];
  if(exact.length>1)return null;
  // Country outlines omit some coastal details. Only accept a unique nearby country.
  const d=0.09, dx=d/Math.max(0.2,Math.cos(lat*Math.PI/180));
  const nearby=new Set([[d,0],[-d,0],[0,dx],[0,-dx],[d,dx],[d,-dx],[-d,dx],[-d,-dx]].flatMap(([y,x])=>contains(lat+y,lon+x)));
  return nearby.size===1?[...nearby][0]:null;
}
export class Tuner {
  country=null; stations=[]; station=null; page=0; busy=false; message='Allow location to discover local stations.';
  audio=new Audio();
  constructor({changed,stopMusic,volume}) {
    this.changed=changed; this.stopMusic=stopMusic; this.volume=volume;
    this.audio.addEventListener('error',()=>{if(this.station){this.message='Stream unavailable or blocked by this browser/provider.';changed()}});
    this.audio.addEventListener('playing',()=>{this.message='Live';changed()});
    this.audio.addEventListener('pause',()=>changed());
  }
  async locate(){
    if(this.busy)return;
    this.stop();this.country=null;this.stations=[];this.page=0;this.busy=true;this.message='Requesting location…';this.changed();
    try {
      if(!navigator.geolocation)throw Error('Location unavailable; use HTTPS or localhost.');
      const p=await new Promise((resolve,reject)=>navigator.geolocation.getCurrentPosition(resolve,reject,{enableHighAccuracy:false,timeout:15000,maximumAge:0}));
      const outlines=await fetch('radio/outlines.json').then(r=>{if(!r.ok)throw Error('Country data unavailable');return r.json()});
      const code=countryAt(outlines,p.coords.latitude,p.coords.longitude);
      if(!code)throw Error('Could not determine your country.');
      const manifest=await fetch('radio/manifest.json').then(r=>r.json());
      const stations=manifest.countries[code]?await fetch('radio/'+code+'.json').then(r=>r.json()):[];
      this.country=code;this.stations=stations.filter(s=>s.country===code);this.message=this.stations.length+' local stations';
    }catch(e){this.message=e.message||'Location permission unavailable.'}
    finally{this.busy=false;this.changed()}
  }
  async tune(id){
    const s=this.stations.find(s=>s.id===id&&s.country===this.country);
    if(!this.country||!s)return;
    this.stopMusic();this.station=s;this.message='Connecting…';this.audio.src=s.url;this.audio.volume=this.volume();this.changed();
    try{await this.audio.play()}catch(e){if(this.station===s){this.message='Could not play: '+e.message;this.changed()}}
  }
  stop(){this.message=this.country?'Radio stopped.':'Allow location to discover local stations.';this.station=null;this.audio.pause();this.audio.removeAttribute('src');this.audio.load()}
  toggle(){if(this.station){if(this.audio.paused)this.tune(this.station.id);else this.audio.pause()}}
  step(n){if(!this.stations.length)return;const i=this.stations.indexOf(this.station);this.tune(this.stations[i<0?(n<0?this.stations.length-1:0):(i+n+this.stations.length)%this.stations.length].id)}
  clear(){this.stop();this.country=null;this.stations=[];this.page=0;this.message='Location cleared.';this.changed()}
}
