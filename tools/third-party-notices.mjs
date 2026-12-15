import fs from 'node:fs';
import path from 'node:path';
const data=JSON.parse(fs.readFileSync(process.argv[2],'utf8').replace(/^\uFEFF/,''));
const notices=['THIRD-PARTY DEPENDENCIES AND LICENSE TEXTS','Resolved Cargo inventory, including packages not used on Windows.','Application and workspace backend are supplied by the project for testing.'];
for(const pkg of data.packages.sort((a,b)=>a.name.localeCompare(b.name))){
 if(!pkg.source)continue;
 notices.push('\n'+'='.repeat(72),pkg.name+' '+pkg.version,'License: '+(pkg.license||'Refer to package repository'),'Repository: '+(pkg.repository||pkg.homepage||'(not declared)'));
 const dir=path.dirname(pkg.manifest_path);let found=false;
 for(const entry of fs.readdirSync(dir,{withFileTypes:true})){
  if(!entry.isFile()||!/^(licen[cs]e|copying|notice)([-_.].*)?$/i.test(entry.name))continue;
  const file=path.join(dir,entry.name);if(fs.statSync(file).size>500000)continue;
  notices.push('\n--- '+entry.name+' ---\n',fs.readFileSync(file,'utf8'));found=true;
 }
 if(!found)notices.push('No license text at registry archive root; refer to the declared license and package repository.');
}
fs.writeFileSync(process.argv[3],notices.join('\n'));
