import fs from 'node:fs';
import path from 'node:path';

const out = path.dirname(new URL(import.meta.url).pathname);
const C = { bg:'#080f18', panel:'#101d28', panel2:'#142633', line:'#31515a', dim:'#77919a', text:'#e6f4f2', teal:'#21d4c2', lime:'#c5f74f', purple:'#ba91ff', red:'#ff7880', amber:'#ffd27a', dark:'#07151a' };
const esc = s => String(s).replaceAll('&','&amp;').replaceAll('<','&lt;').replaceAll('>','&gt;');
let a=[];
function rect(x,y,w,h,fill=C.panel,stroke='none',r=0,sw=1){a.push(`<rect x="${x}" y="${y}" width="${w}" height="${h}" rx="${r}" fill="${fill}" stroke="${stroke}" stroke-width="${sw}"/>`)}
function line(x1,y1,x2,y2,color=C.line,sw=1){a.push(`<line x1="${x1}" y1="${y1}" x2="${x2}" y2="${y2}" stroke="${color}" stroke-width="${sw}"/>`)}
function t(x,y,s,size=21,color=C.text,weight=400,anchor='start'){a.push(`<text x="${x}" y="${y}" fill="${color}" font-family="Menlo,DejaVu Sans Mono,monospace" font-size="${size}" font-weight="${weight}" text-anchor="${anchor}">${esc(s)}</text>`)}
function panel(x,y,w,h,title,accent=C.teal){rect(x,y,w,h,C.panel,C.line,7);rect(x,y,5,h,accent);t(x+22,y+35,title,18,accent,700)}
function pill(x,y,s,color=C.teal,w){const ww=w??Math.max(58,s.length*12+26);rect(x,y,ww,29,C.panel2,color,5);t(x+ww/2,y+21,s,15,color,700,'middle');return ww}
function row(y,label,value,{selected=false,sub='',color=C.text,x=74,w=1452}={}){if(selected)rect(x,y-27,w,45,'#15525b',C.teal,4);t(x+16,y,label,20,selected?C.lime:C.text,selected?700:400);t(x+550,y,value,20,color);if(sub)t(x+550,y+22,sub,15,C.dim)}
function base(section,step,title){a=[];rect(0,0,1600,900,C.bg);rect(0,0,1600,7,C.teal);rect(0,7,1600,70,C.panel);t(43,50,'◆ agentenv',29,C.lime,700);t(306,47,section.toUpperCase(),18,C.purple,700);t(1537,47,step,17,C.dim,400,'end');line(42,76,1558,76,C.line);t(48,123,title,28,C.text,700);line(42,159,1558,159,C.line);}
function footer(keys,workspace='demo · /projects/demo',status='Ready'){rect(0,827,1600,73,C.panel);line(0,827,1600,827,C.teal,2);t(46,858,keys,17,C.text);t(46,884,`WORKSPACE  ${workspace}`,15,C.dim);t(1540,883,`● ${status}`,15,C.lime,700,'end')}
function save(name){const svg=`<svg xmlns="http://www.w3.org/2000/svg" width="1600" height="900" viewBox="0 0 1600 900">${a.join('')}</svg>`;fs.writeFileSync(path.join(out,name+'.svg'),svg)}

function progress(kind,heading,steps,active,detail,activity,status){
  base(kind,'IN PROGRESS',heading);
  panel(42,198,947,605,'STEPS');
  let y=266;
  steps.forEach((s,i)=>{
    let col=i<active?C.lime:i===active?C.teal:C.dim;
    let mark=i<active?'✓':i===active?'◉':'○';
    if(i===active)rect(72,y-29,886,85,'#15525b',C.teal,4);
    t(91,y,mark,22,col,700);
    t(135,y,s,20,i===active?C.text:col,i===active?700:400);
    if(i===active){t(136,y+25,'✓ '+detail[0],15,C.lime);t(136,y+47,'↳ '+detail[1],15,C.text);y+=112}
    else y+=64;
  });
  panel(1012,198,546,605,'ACTIVITY',C.purple);
  activity.forEach((entry,i)=>t(1044,278+i*53,entry,17,i===activity.length-1?C.teal:C.text));
  line(1042,445,1524,445);
  t(1044,490,`${active} of ${steps.length} steps complete`,18,C.text);
  rect(1044,518,452,12,C.panel2,C.line,6);
  rect(1044,518,active/steps.length*452,12,C.teal,'none',6);
  footer('↑↓ Steps  ·  l Log  ·  Esc Background  ·  q Close','demo · ~/work/demo-repo',status);
}
progress('Apply','Applying configuration',['Check configuration','Sync marketplaces','Resolve profiles and skills','Reconcile managed files','Register native agents','Verify result'],3,['17 files found','Comparing AGENTS.md and skills'],['Selections: selections.yaml','Managed files: 17','Current file: AGENTS.md'],'17 files found');save('07-apply');
progress('Workspace cleanup','Cleaning up workspaces',['Read workspace registry','Check private projects','Check code checkouts','Remove stale registrations','Summarize result'],3,['2 stale paths found','Removing local registrations'],['Registered workspaces: 5','Missing directories: 2','Removing 2 entries'],'Removing 2 entries');save('08-workspace-cleanup');
progress('Doctor','Checking workspace health',['Check AgentEnv installation','Validate project configuration','Check marketplace sources','Compare managed files','Check native agents','Summarize findings'],3,['Managed files indexed','AGENTS.md differs from expected'],['Installation: OK','Marketplaces: OK','Drift: AGENTS.md'],'1 warning · 0 errors');save('09-doctor');

base('Workspace load','SELECT WORKSPACE','Which workspace do you want to load?');
panel(42,198,595,605,'WORKSPACES');rect(70,265,537,67,'#15525b',C.teal,4);t(89,297,'▸  Demo Project',21,C.lime,700);t(117,320,'demo · loaded',15,C.teal);t(90,374,'   Client Portal',21);t(117,397,'client-portal',15,C.dim);t(90,450,'   Internal Tools',21);t(117,473,'internal-tools',15,C.dim);line(74,510,602,510);t(91,551,'3 registered · 1 loaded',16,C.dim);
panel(660,198,898,605,'DEMO PROJECT',C.purple);t(694,270,'ID',16,C.dim);t(924,270,'demo',19);t(694,319,'Config directory',16,C.dim);t(924,319,'~/work/demo-config',19);t(694,368,'Repository',16,C.dim);t(924,368,'github · dummy-project-repo',19);t(694,417,'Target directory',16,C.dim);t(924,417,'~/work/demo-repo',19);t(694,466,'Agents',16,C.dim);t(924,466,'codex · claude-code',19);t(694,515,'Specification',16,C.dim);t(924,515,'openspec',19);line(693,553,1526,553);pill(694,579,'Ready',C.lime,112);
footer('↑↓ Select workspace  ·  Enter Load  ·  / Search  ·  Esc Cancel','demo · ~/work/demo-repo','3 workspaces');save('10-workspace-load');
