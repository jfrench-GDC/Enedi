"""Print companion. All dimensions are points measured from the top left."""
from io import BytesIO
import fitz
from reportlab.pdfgen.canvas import Canvas
from reportlab.pdfbase import pdfmetrics
from reportlab.pdfbase.ttfonts import TTFont
from reportlab.lib.colors import HexColor
from reportlab.lib.utils import ImageReader
from reportlab.lib.utils import simpleSplit

def render(o,dest,art,refs,fonts):
    for name,file in [('F','IMFeENrm28P'),('S','IMFeENsc28P'),('A','Alegreya-Regular'),('M','Alegreya-Medium')]:
        pdfmetrics.registerFont(TTFont(name,str(fonts/(file+'.ttf'))))
    W,H=612,792
    t=o['tokens']
    p=t['palette']
    I,B,R,P,U=p['ink'],p['paper'],p['oxblood'],p['bone-2'],p['reading-soft']
    C=Canvas(str(dest),pagesize=(W,H),pageCompression=1)
    C.setTitle('Enedi  /  Brand & Design System'); C.setAuthor('Enedi Engine')
    fitz.TOOLS.mupdf_display_warnings(False)
    def rect(x,y,w,h,c):
        C.setFillColor(HexColor(c)); C.rect(x,H-y-h,w,h,fill=1,stroke=0)
    def text(x,y,s,f='A',z=14,c=I,align='left'):
        C.setFillColor(HexColor(c)); C.setFont(f,z)
        width=pdfmetrics.stringWidth(s,f,z)
        if align=='center': x-=width/2
        if align=='right': x-=width
        if x<0 or x+width>W+1: raise ValueError((C.getPageNumber(),s))
        C.drawString(x,H-y,s)
    def para(x,y,s,w,z=14,f='A',c=I):
        for line in simpleSplit(s,f,z,w):
            text(x,y,line,f,z,c);y+=z*1.32
        return y
    def picture(n,x,y,w,h):
        if isinstance(n,str):
            with fitz.open(art/(n+'.svg')) as a:
                scale=min(1800/a[0].rect.width,2000/a[0].rect.height)
                src=ImageReader(BytesIO(a[0].get_pixmap(matrix=fitz.Matrix(scale,scale),alpha=True).tobytes('png')))
        else: src=str(n)
        C.drawImage(src,x,H-y-h,w,h,mask='auto',preserveAspectRatio=True,anchor='c')
    def label(x,y,s):text(x,y,s,'S',13,R)
    def page(section,name,key=None):
        C.showPage();n=C.getPageNumber()
        key=key or 'n'+str(n)
        C.bookmarkPage(key);C.addOutlineEntry(name,key)
        rect(0,0,W,H,P);rect(42,49,528,1,R)
        label(42,38,section);text(570,38,'Enedi Engine','S',13,I,'right')
        text(42,107,name,'F',min(40,520/pdfmetrics.stringWidth(name,'F',1)))
        rect(42,741,528,.65,U);text(42,762,'Brand & Design System    /    First edition','S',11,U)
        text(570,762,'%02d'%n,'M',13,R,'right')
    def plate(i,sec,key=None):
        d=o['chapters'][i];page(sec,d['title'],key)
        para(43,147,d['intro'],522,19,'F',R)
        picture(d['art'],54,192,504,283)
        for j,k in enumerate('abc'):
            y=511+j*75
            label(43,y,'0'+str(j+1));para(86,y,d[k],478,13.5)
    def rows(data,y=176,gap=92):
        for j,(a,b) in enumerate(data):
            yy=y+j*gap;rect(42,yy-23,528,.5,U)
            para(42,yy,a,143,17,'F',R)
            last=para(201,yy,b,365,13.4)
            if last>yy+gap: raise ValueError(a)
    rect(0,0,W,H,B);rect(0,0,612,8,R)
    picture('lockup',191,46,230,61)
    picture('hero-woodcut',100,135,412,374)
    text(306,579,'Brand & Design System','F',49,I,'center')
    text(306,624,'A field guide for designing, writing and building Enedi','A',17,R,'center')
    rect(42,704,528,1,R);label(42,731,'First edition    /    Release candidate 1')
    text(570,731,'Workbench v1.3','S',13,I,'right')
    page('Reader’s guide','Using this book')
    para(42,155,'Begin with the decision a person is trying to make. Find its pattern, inspect the reference screen and use the check to review the result.',509,18)
    for j,(name,k,n) in enumerate([('Brand and voice','brand',3),('Visual identity','visual',5),('Design foundations','base',7),('Component catalogue','parts',11),('Interaction and rule behaviour','ux',17),('Product patterns and screen atlas','products',19),('Implementation and review','release',37)]):
        y=256+j*51
        rect(42,y-27,528,.5,U);label(42,y,'0'+str(j+1));text(89,y,name,'F',21)
        text(566,y,'%02d'%n,'M',15,R,'right');C.linkRect('',k,(42,H-y-12,570,H-y+25),relative=0,thickness=0)
    rect(42,609,528,104,I);text(59,637,'How to read the evidence','S',14,B)
    para(59,662,'The light press and v1.3 captures are references. Component checks, motion, spacing and future marketplace patterns are proposals. The acceptance suite defines engine behaviour. A picture cannot prove it.',484,12.7,'A',B)
    plate(0,'01    Brand and voice','brand');plate(1,'01    Brand and voice')
    page('02    Visual identity','The standing stone','visual')
    picture('lockup',81,149,450,112);rect(42,299,528,176,I);picture('lockup-dark',81,331,450,112)
    picture('mark',48,521,90,90);picture('wordmark',188,511,360,104)
    para(42,657,'Use the supplied drawing, including the red rule. Keep it upright and undistorted. On crowded bars use the stone alone with an accessible name. Start with clear space of half the stone’s height. Increase it when the surrounding art is busy.',520,14)
    plate(2,'02    Visual identity')
    page('03    Design foundations','The press palette','base')
    for idx,k in enumerate(['paper','ink','oxblood','bone-2','ink-deep','ink-raise','reading','reading-soft','kicker']):
        x=42+176*(idx%3);y=144+(idx//3)*109;c=p[k];fg=I if k in ('paper','bone-2','kicker') else B
        rect(x,y,176,109,c);text(x+14,y+38,k.replace('-',' ').capitalize(),'F',20,fg);text(x+14,y+83,c,'M',14,fg)
    rows([('Paper','Bone carries reading and authoring. Put darker reading ink on the Book page. Use a paler sheet only to distinguish an object.'),('Ink','Deep ink grounds the rail. Raised ink identifies an active plate. Pair it with a leading rule or current marker.'),('Oxblood','Use for the primary action, links and focus on paper. Use bone for focus on ink. Reserve status colours for meaning.')],517,77)
    page('03    Design foundations','Accessible pairs')
    para(42,143,'Each strip uses its real foreground and background. Ratios come from design/tokens.yaml and the measured relative luminance.',517,15)
    for i,(name,v) in enumerate(t['pairs'].items()):
        y=190+i*41
        rect(42,y,528,41,v['bg']);text(54,y+26,name,'M',13,v['fg']);text(287,y+26,v['fg']+'  /  '+v['bg'],'A',13,v['fg']);text(548,y+26,str(v['ratio'])+' : 1','M',13,v['fg'],'right')
    para(42,680,'Keep text at 4.5 : 1 or better. Recheck the final render over grain or artwork. Add a word and a recovery action to every warning. Colour alone cannot explain a failure.',524,13.5)
    page('03    Design foundations','Type and rhythm')
    label(42,160,'IM Fell English    /    Heading');text(42,228,'Look harder','F',62)
    label(42,278,'IM Fell English SC    /    Navigation');text(42,320,'Ruleset overview','S',29)
    label(42,371,'Alegreya    /    Reading and figures');para(42,413,'A lantern burns on top of a barrel. There is a mark in the wax. What do you want to do?',492,23)
    rows([('Studio','Set the page title at 30–44 px and row titles at 21 px. Use 17 px body text, rising to 18 px in wide editors.'),('Details','Choose lining, tabular figures for prices, odds and rolls. Keep small caps in their natural case. Reserve monospace for technical IDs.'),('Public pages','Fraunces 600 is for the hero duty line and section headings. Keep other titles in Fell. The wordmark is drawn artwork.')],521,74)
    page('03    Design foundations','The working frame')
    for x,w,c,a,b in [(42,91,I,'Rail','220'),(133,301,B,'Paper','Fluid'),(434,136,I,'Inspector','315–388')]:
        rect(x,142,w,153,c);fg=I if c==B else B
        text(x+w/2,210,a,'F',19,fg,'center');text(x+w/2,238,b,'M',14,fg,'center')
    rows([('Desktop','Use 25vw for the inspector within its limits. At 1200 px or less the rail becomes 183 px and the inspector 296 px.'),('Menu','At 1020 px replace the rail with Menu and use a 314 px inspector. At 780 px use a drawer up to 93vw or 360 px. Stack at 550 px.'),('Gutters','Allow 23 px around paper and 29 by 25 px in the inspector. On narrow paper use 19 by 17 px. Start with 4, 6, 8, 12, 16, 24, 32, 48 and 64 px.'),('Controls','Studio buttons start at 36 px with a 7 px gap. Aim for 44 px on touch. Public controls use 48 px and a 52 px primary.'),('Motion','Try 120 ms for feedback and 180 ms for a drawer. With reduced motion, show the end state immediately. Use a 2 px focus ring with a 3 px gap.')],345,78)
    for j in range(6):
        group=o['components'][j*4:j*4+4]
        page('04    Component catalogue',group[0]['family'],'parts' if not j else None)
        for k,v in enumerate(group):
            y=154+145*k;rect(42,y-23,528,.7,U)
            label(42,y,'%02d'%(4*j+k+1));text(82,y,v['name'],'F',22)
            text(82,y+23,v['anatomy'],'M',12.5,U)
            para(82,y+48,v['behavior'],480,13.2)
            rect(82,y+82,2,29,R);para(93,y+92,v['check'],467,12.5,'A',R)
    page('05    Interaction and rule behaviour','From passage to outcome','ux')
    rows([('01    Book','Write “Study the wax”. Bind the passage to Look harder by identity. Keep a return anchor. Let the author know whether the link opens a definition or runs a procedure.'),('02    Engine values','Define a shared difficulty of 12. List its readers and any local overrides. A change to this value must invalidate stale previews.'),('03    Engine','Read the target in Compare. Check Vision before charging it. Trace the branch, the spend and the knowledge grant separately.'),('04    Try It','Start from a clean fixture. Compare a total of 12 against the edited target. At zero Vision the refusal happens before spending.'),('05    Table','If the sigil is visible, offer Recall for 1 Insight. Keep this a separate decision. The barrel remains sealed.'),('06    Review','Reload the draft. Verify that the Book, the procedure and the trace agree. Run an unrelated latch check to catch accidental changes.')],163,94)
    page('05    Interaction and rule behaviour','What changed?')
    para(42,150,'A worked example for the rule lab. The fixture uses 10 + 2 and a partial band three points wide. Each row starts from a fresh state.',516,16)
    for j,row in enumerate([['Target','Vision','Result','Features','Recall'],['12','1 to 0','Success','2','Available'],['15','1 to 0','Partial','1','Available'],['16','1 to 0','Miss','0','Locked'],['12','0 to 0','Refused','0','Locked']]):
        y=211+j*42;rect(42,y,528,42,I if j==0 else B if j%2 else P)
        for x,s in zip([55,147,244,364,463],row):text(x,y+26,s,'M',14,B if not j else I)
    rows([('Preserve','The barrel stays sealed. The independent latch difficulty stays at 9. A changed result alone cannot establish that the change was scoped correctly.'),('Explain','A failed roll spends Vision. A refusal does not. Show the cost and next available action in words. Avoid exposing any unrevealed clue.'),('Recover','A failed write keeps the draft. Retry from the same state. For a broken binding, link to the affected step and let the author select a replacement.')],474,87)
    for j in range(4):plate(j+3,'06    Product patterns','products' if not j else None)
    for j,s in enumerate(o['screens']):
        page('06    Workbench v1.3    /    Plate %02d'%(j+1),s['name'])
        picture(refs/(s['id']+'.png'),42,136,528,330)
        picture(refs/'390x844'/(s['id']+'.png'),458,486,111,242)
        para(42,508,s['intent'],393,20,'F',R)
        para(42,563,s['action'],392,14)
        label(42,641,'Acceptance check')
        para(42,669,s['proof'],392,14)
    page('07    Implementation and review','One change, one review','release')
    rows([('Authority','Use the press site for identity, the v1.3 workbench for authoring layout and the acceptance catalogue for behaviour. Check native regressions against current Studio.'),('Edit','Update design/tokens.yaml for semantic pairs. Put extra foundations in foundations.json and editorial patterns in catalogue.py. Keep source illustrations in the existing asset library.'),('Generate','Run build.py in design/system. Commit system.json, tokens.css and tokens.rs together. Native and web owners opt into the exports in their own implementations.'),('Exercise','Run the fixture tests and the relevant product tests. Try a blank draft, a populated project, an invalid reference, a failed write and a restored session.'),('Inspect','Capture desktop, tablet and phone. Check enlarged text, reduced motion, keyboard traversal and focus restoration. Compare the same fixture before and after.'),('Release','Record the affected pattern, source revision, evidence and any gaps. Version breaking token changes with a migration path. Regenerate both guides together.')],164,94)
    assert C.getPageNumber()==37
    C.save()
