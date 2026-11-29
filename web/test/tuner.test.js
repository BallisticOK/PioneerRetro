import { test } from 'node:test';
import assert from 'node:assert/strict';
import { chromium } from 'playwright';
import { createServer } from 'node:http';
import { readFile } from 'node:fs/promises';
import { resolve, extname } from 'node:path';
import { countryAt } from '../js/tuner.js';
const root=resolve(import.meta.dirname,'..');
test('country mapping, tuner gate, paging, EQ and radio audio',async()=>{
 const outlines=JSON.parse(await readFile(resolve(root,'radio/outlines.json')));
 assert.equal(countryAt(outlines,-42.88,147.33),'AU');
 assert.equal(countryAt(outlines,51.5,-0.12),'GB');
 assert.equal(countryAt(outlines,0,-140),null);
 const au=JSON.parse(await readFile(resolve(root,'radio/AU.json')));
 assert.equal(au.length,1811);
 assert.ok(au.every(s=>s.country==='AU'));
 const manifest=JSON.parse(await readFile(resolve(root,'radio/manifest.json')));
 assert.equal(Object.values(manifest.countries).reduce((a,b)=>a+b,0),60999);
 const tone=await readFile(resolve(root,'../tests/fixtures/tone.wav'));
 const server=createServer(async(req,res)=>{
   try{
     const path=resolve(root,'.'+(req.url==='/'?'/index.html':req.url));
     if(!path.startsWith(root))throw Error();
     res.setHeader('Content-Type',({'.js':'text/javascript','.html':'text/html','.css':'text/css','.json':'application/json'})[extname(path)]||'application/octet-stream');
     res.end(await readFile(path));
   }catch{res.writeHead(404).end()}
 });
 await new Promise(r=>server.listen(0,'127.0.0.1',r));
 const browser=await chromium.launch({channel:'msedge',headless:true});
 try{
   const origin='http://127.0.0.1:'+server.address().port;
   const context=await browser.newContext({geolocation:{latitude:-42.88,longitude:147.33},permissions:['geolocation'],viewport:{width:1200,height:850}});
   const page=await context.newPage();
   const errors=[];page.on('pageerror',e=>errors.push(e.message));
   await page.addInitScript(()=>{const NativeAudio=window.Audio;window.Audio=function(...args){const el=new NativeAudio(...args);window.qaRadio=el;return el}});
   await page.route('**/radio/AU.json',route=>route.fulfill({json:au.map((s,i)=>i===0?{...s,url:origin+'/qa-radio.wav'}:s)}));
   await page.route('**/qa-radio.wav',route=>route.fulfill({body:tone,contentType:'audio/wav'}));
   await page.goto(origin);
   await page.getByRole('button',{name:'Tuner',exact:true}).click();
   assert.equal(await page.locator('#panel .track').count(),0);
   await page.getByRole('button',{name:'Detect my country'}).click();
   await page.getByText('AU · 1811 local stations').waitFor();
   assert.equal(await page.locator('#panel .track').count(),100);
   await page.getByRole('button',{name:'Next page'}).click();
   assert.equal(await page.locator('#panel .track strong').first().textContent(),au[100].name);
   await page.getByRole('button',{name:'Previous page'}).click();
   await page.locator('#panel .track').first().getByRole('button',{name:'TUNE'}).click();
   await page.waitForFunction(()=>window.qaRadio.currentTime>0.2);
   assert.equal(await page.locator('#source').textContent(),'TUNER');
   await page.screenshot({path:resolve(root,'../tests/screenshots/web-tuner.png')});
   await page.getByRole('button',{name:'Clear location'}).click();
   assert.equal(await page.locator('#panel .track').count(),0);
   assert.ok(await page.evaluate(()=>window.qaRadio.paused));
   await page.getByRole('button',{name:'Equalizer',exact:true}).click();
   assert.equal(await page.locator('.eq input').count(),10);
   await page.setViewportSize({width:390,height:844});
   assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth+2));
   await page.screenshot({path:resolve(root,'../tests/screenshots/web-equalizer-mobile.png')});
   assert.deepEqual(errors,[]);
 }finally{await browser.close();await new Promise(r=>server.close(r))}
});
