import { execFileSync } from 'node:child_process';
import { mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';

const NS = 'xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"';
const RT = 'http://schemas.openxmlformats.org/officeDocument/2006/relationships';
const GRP = '<p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>';
const TITLE = [838200, 365125, 10515600, 1325563];
const BODY = [838200, 1825625, 5181600, 4351338];
const xfrm = ([x, y, w, h]) => `<a:xfrm><a:off x="${x}" y="${y}"/><a:ext cx="${w}" cy="${h}"/></a:xfrm>`;
const sld = (body) => `<?xml version="1.0"?><p:sld ${NS}><p:cSld><p:spTree>${GRP}${body}</p:spTree></p:cSld></p:sld>`;
const sp = (ph, at, paras) => `<p:sp><p:nvSpPr><p:cNvPr id="9" name="框"/><p:cNvSpPr/><p:nvPr>${ph}</p:nvPr></p:nvSpPr><p:spPr>${at ? xfrm(at) : ''}</p:spPr><p:txBody><a:bodyPr/><a:lstStyle/>${paras}</p:txBody></p:sp>`;
const chart = '<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="7" name="chart"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="838200" y="1825625"/><a:ext cx="10515600" cy="4351338"/></p:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart"/></a:graphic></p:graphicFrame>';
const rels = (items) => `<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">${items.map(([id, ty, t]) => `<Relationship Id="${id}" Type="${RT}/${ty}" Target="${t}"/>`).join('')}</Relationships>`;

export function writeTextPptx(file, work) {
  rmSync(work, { recursive: true, force: true });
  const put = (rel, text) => { mkdirSync(dirname(join(work, rel)), { recursive: true }); writeFileSync(join(work, rel), text); };
  const slides = [
    sld(sp('<p:ph type="title"/>', null, '<a:p><a:r><a:rPr lang="zh-CN"/><a:t>年度总结</a:t></a:r></a:p>') + sp('<p:ph idx="1"/>', BODY, '<a:p><a:r><a:t>第一季度增长</a:t></a:r></a:p><a:p><a:r><a:t>第二季度持平</a:t></a:r></a:p>')),
    sld(sp('<p:ph type="title"/>', null, '<a:p><a:r><a:t>图表页</a:t></a:r></a:p>') + chart),
  ];
  put('[Content_Types].xml', '<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"/>');
  const ids = slides.map((_, i) => `<p:sldId id="${256 + i}" r:id="rId${10 + i}"/>`).join('');
  put('ppt/presentation.xml', `<?xml version="1.0"?><p:presentation ${NS}><p:sldMasterIdLst><p:sldMasterId id="2147483648" r:id="rId1"/></p:sldMasterIdLst><p:sldIdLst>${ids}</p:sldIdLst><p:sldSz cx="12192000" cy="6858000"/><p:defaultTextStyle><a:lvl1pPr><a:defRPr sz="1800"/></a:lvl1pPr></p:defaultTextStyle></p:presentation>`);
  put('ppt/_rels/presentation.xml.rels', rels([['rId1', 'slideMaster', 'slideMasters/slideMaster1.xml'], ...slides.map((_, i) => [`rId${10 + i}`, 'slide', `slides/slide${i + 1}.xml`])]));
  const clr = [['dk1', '203864'], ['lt1', 'FFFFFF'], ['dk2', '44546A'], ['lt2', 'E7E6E6'], ['accent1', 'C00000'], ['accent2', 'ED7D31'], ['accent3', 'A5A5A5'], ['accent4', 'FFC000'], ['accent5', '5B9BD5'], ['accent6', '70AD47'], ['hlink', '0563C1'], ['folHlink', '954F72']].map(([k, v]) => `<a:${k}><a:srgbClr val="${v}"/></a:${k}>`).join('');
  const font = '<a:latin typeface="Arial"/><a:ea typeface=""/><a:cs typeface=""/><a:font script="Hans" typeface="等线"/>';
  const solid = '<a:solidFill><a:schemeClr val="phClr"/></a:solidFill>';
  put('ppt/theme/theme1.xml', `<?xml version="1.0"?><a:theme ${NS} name="t"><a:themeElements><a:clrScheme name="c">${clr}</a:clrScheme><a:fontScheme name="f"><a:majorFont>${font}</a:majorFont><a:minorFont>${font}</a:minorFont></a:fontScheme><a:fmtScheme name="f"><a:fillStyleLst>${solid}${solid}${solid}</a:fillStyleLst><a:lnStyleLst/><a:effectStyleLst/><a:bgFillStyleLst>${solid}${solid}${solid}</a:bgFillStyleLst></a:fmtScheme></a:themeElements></a:theme>`);
  const ph = (id, kind, at, body, text) => `<p:sp><p:nvSpPr><p:cNvPr id="${id}" name="占位"/><p:cNvSpPr/><p:nvPr>${kind}</p:nvPr></p:nvSpPr><p:spPr>${at ? xfrm(at) : ''}</p:spPr><p:txBody>${body}<a:lstStyle/><a:p><a:r><a:t>${text}</a:t></a:r></a:p></p:txBody></p:sp>`;
  const bar = `<p:sp><p:nvSpPr><p:cNvPr id="4" name="底条"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr>${xfrm([0, 6600000, 12192000, 258000])}<a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:solidFill><a:schemeClr val="accent1"/></a:solidFill></p:spPr></p:sp>`;
  put('ppt/slideMasters/slideMaster1.xml', `<?xml version="1.0"?><p:sldMaster ${NS}><p:cSld><p:bg><p:bgRef idx="1001"><a:schemeClr val="bg1"/></p:bgRef></p:bg><p:spTree>${GRP}${ph(2, '<p:ph type="title"/>', TITLE, '<a:bodyPr anchor="ctr"/>', '母版标题')}${ph(3, '<p:ph type="body" idx="1"/>', [838200, 1825625, 10515600, 4351338], '<a:bodyPr/>', '母版正文')}${bar}</p:spTree></p:cSld><p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/><p:sldLayoutIdLst><p:sldLayoutId id="2147483649" r:id="rId1"/></p:sldLayoutIdLst><p:txStyles><p:titleStyle><a:lvl1pPr algn="ctr"><a:defRPr sz="4400" b="1"><a:solidFill><a:schemeClr val="tx1"/></a:solidFill><a:latin typeface="+mj-lt"/><a:ea typeface="+mj-ea"/></a:defRPr></a:lvl1pPr></p:titleStyle><p:bodyStyle><a:lvl1pPr marL="342900" indent="-342900"><a:buFont typeface="Arial"/><a:buChar char="•"/><a:defRPr sz="2000"><a:solidFill><a:schemeClr val="tx1"/></a:solidFill><a:latin typeface="+mn-lt"/><a:ea typeface="+mn-ea"/></a:defRPr></a:lvl1pPr></p:bodyStyle><p:otherStyle><a:lvl1pPr><a:defRPr sz="1800"><a:solidFill><a:schemeClr val="tx1"/></a:solidFill></a:defRPr></a:lvl1pPr></p:otherStyle></p:txStyles></p:sldMaster>`);
  put('ppt/slideMasters/_rels/slideMaster1.xml.rels', rels([['rId1', 'slideLayout', '../slideLayouts/slideLayout1.xml'], ['rId2', 'theme', '../theme/theme1.xml']]));
  put('ppt/slideLayouts/slideLayout1.xml', `<?xml version="1.0"?><p:sldLayout ${NS}><p:cSld><p:spTree>${GRP}${ph(2, '<p:ph type="title"/>', null, '<a:bodyPr/>', '版式标题')}${ph(3, '<p:ph idx="1"/>', null, '<a:bodyPr/>', '版式正文')}</p:spTree></p:cSld></p:sldLayout>`);
  put('ppt/slideLayouts/_rels/slideLayout1.xml.rels', rels([['rId1', 'slideMaster', '../slideMasters/slideMaster1.xml']]));
  slides.forEach((x, i) => {
    put(`ppt/slides/slide${i + 1}.xml`, x);
    put(`ppt/slides/_rels/slide${i + 1}.xml.rels`, rels([['rId1', 'slideLayout', '../slideLayouts/slideLayout1.xml']]));
  });
  rmSync(file, { force: true });
  execFileSync('zip', ['-q', '-r', file, '.'], { cwd: work });
  rmSync(work, { recursive: true, force: true });
  return file;
}
