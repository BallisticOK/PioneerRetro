const fs = require('fs');
const path = require('path');
const blume = process.argv[2] || 'D:/Projects/Blume';
const root = path.resolve(__dirname, '..');
const source = JSON.parse(fs.readFileSync(path.join(blume,'data/radio/radios.json'),'utf8'));
const groups = {};
for (const s of source.stations) {
  if (!/^[A-Z]{2}$/.test(s.country) || !/^https?:\/\//i.test(s.url || '')) continue;
  (groups[s.country] ||= []).push({id:s.id,name:s.name,url:s.url,country:s.country,genre:s.genre || '',codec:s.codec || '',hls:!!s.hls});
}
const topo = require(path.join(blume,'node_modules/topojson-client'));
const world = require(path.join(blume,'node_modules/world-atlas/countries-50m.json'));
const codes = require(path.join(blume,'src/settings/radioCountries')).polygons;
const outlines = {};
for(const f of topo.feature(world,world.objects.countries).features){
  const code=codes[f.id ?? 'name:'+f.properties.name];
  if(!code || !f.geometry) continue;
  (outlines[code] ||= []).push(...(f.geometry.type==='Polygon'?[f.geometry.coordinates]:f.geometry.coordinates));
}
const dir=path.join(root,'web/radio');
fs.mkdirSync(dir,{recursive:true});
for(const [code,stations] of Object.entries(groups)){
  stations.sort((a,b)=>a.name.localeCompare(b.name));
  fs.writeFileSync(path.join(dir,code+'.json'),JSON.stringify(stations));
}
fs.writeFileSync(path.join(dir,'outlines.json'),JSON.stringify(outlines));
fs.writeFileSync(path.join(root,'shared/radio-catalog.json'),JSON.stringify(groups));
fs.writeFileSync(path.join(dir,'manifest.json'),JSON.stringify({source:'Blume',generatedAt:source.generatedAt,countries:Object.fromEntries(Object.entries(groups).map(([k,v])=>[k,v.length]))}));
fs.copyFileSync(path.join(blume,'node_modules/world-atlas/LICENSE'),path.join(dir,'WORLD-ATLAS-LICENSE.txt'));
console.log(Object.keys(groups).length,Object.values(groups).reduce((n,v)=>n+v.length,0));
