# Draws curve.svg from log.csv: python3 plot.py log.csv curve.svg
# SPDX-License-Identifier: GPL-3.0-or-later
import csv,sys,datetime as dt
src,out=sys.argv[1],sys.argv[2]
t=lambda s:dt.datetime.fromisoformat(s.replace('Z','+00:00'))
start=t('2026-12-20T13:28:00Z'); stop=t('2026-12-21T22:36:00Z')
rows=[r for r in csv.DictReader(open(src)) if r['why']=='awake' and start<=t(r['time_utc'])<=stop]
hours=lambda r:(t(r['time_utc'])-start).total_seconds()/3600
pts=[(hours(r),float(r['battery_volts'])) for r in rows]
panel_c=[(hours(r),float(r['panel_celsius'])) for r in rows]
chip_c=[(hours(r),float(r['chip_celsius'])) for r in rows]

def cubic_fit(p):
    # Least squares v = a + b*x + c*x^2 + d*x^3, by the normal equations; plain Python.
    n=4; M=[[0.0]*(n+1) for _ in range(n)]
    for x,y in p:
        pw=[x**i for i in range(n)]
        for i in range(n):
            for j in range(n): M[i][j]+=pw[i]*pw[j]
            M[i][n]+=pw[i]*y
    for i in range(n):
        k=max(range(i,n),key=lambda r:abs(M[r][i])); M[i],M[k]=M[k],M[i]
        for r in range(n):
            if r!=i:
                f=M[r][i]/M[i][i]; M[r]=[a-f*b for a,b in zip(M[r],M[i])]
    c=[M[i][n]/M[i][i] for i in range(n)]
    return lambda x:sum(c[i]*x**i for i in range(n))
smooth=cubic_fit(pts)
dev=[(h,1000*(v-smooth(h))) for h,v in pts]
measured=[(3.40,0),(3.46,5),(3.55,13),(3.60,20),(3.70,38),(3.80,47),(3.90,68),(4.00,80),(4.09,95),(4.15,100)]
B1,B2,INK,INK2,GRID='#257de0','#f47230','#191919','#666666','#e6e6e6'
W,H=760,340; o=[]
o.append(f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {W} {H*4+70}" font-family="system-ui,-apple-system,Segoe UI,sans-serif" font-size="12">')
o.append(f'<rect width="{W}" height="{H*4+70}" fill="#ffffff"/>')
def panel(y0,title,xr,yr,xt,yt,xlab,ylab,fx,fy):
    L,R,T,Bm=60,W-110,y0+40,y0+H-60
    X=lambda v:L+(v-xr[0])/(xr[1]-xr[0])*(R-L); Y=lambda v:Bm-(v-yr[0])/(yr[1]-yr[0])*(Bm-T)
    o.append(f'<text x="{L}" y="{y0+22}" font-size="14" font-weight="600" fill="{INK}">{title}</text>')
    for v in yt:
        o.append(f'<line x1="{L}" x2="{R}" y1="{Y(v):.1f}" y2="{Y(v):.1f}" stroke="{GRID}"/>')
        o.append(f'<text x="{L-8}" y="{Y(v)+4:.1f}" text-anchor="end" fill="{INK2}">{fy(v)}</text>')
    for v in xt:
        o.append(f'<text x="{X(v):.1f}" y="{Bm+18}" text-anchor="middle" fill="{INK2}">{fx(v)}</text>')
    o.append(f'<line x1="{L}" x2="{R}" y1="{Bm}" y2="{Bm}" stroke="{INK2}"/>')
    o.append(f'<text x="{(L+R)/2}" y="{Bm+36}" text-anchor="middle" fill="{INK2}">{xlab}</text>')
    o.append(f'<text transform="translate({L-44},{(T+Bm)/2}) rotate(-90)" text-anchor="middle" fill="{INK2}">{ylab}</text>')
    return X,Y,L,R
def line(X,Y,p,c,dash=''):
    d=' '.join(f'{X(a):.1f},{Y(b):.1f}' for a,b in p)
    o.append(f'<polyline points="{d}" fill="none" stroke="{c}" stroke-width="2" stroke-linejoin="round"{dash}/>')
# Panel 1: volts over time
X,Y,L,R=panel(0,'Drain test, kept awake: battery volts over 33 hours',(0,34),(3.35,4.2),range(0,35,4),[3.4,3.6,3.8,4.0,4.2],
  'Hours since unplugged (2026-12-20 13:28 UTC)','Volts (read under load)',lambda v:str(v),lambda v:f'{v:.1f}')
for v,name in [(3.55,'low 3.55 V'),(3.40,'empty 3.40 V')]:
    o.append(f'<line x1="{L}" x2="{R}" y1="{Y(v):.1f}" y2="{Y(v):.1f}" stroke="{INK2}" stroke-dasharray="4 4"/>')
    o.append(f'<text x="{R+6}" y="{Y(v)+4:.1f}" fill="{INK2}">{name}</text>')
o.append(f'<rect x="{X(9):.1f}" y="{Y(4.2):.1f}" width="{X(14)-X(9):.1f}" height="{Y(3.35)-Y(4.2):.1f}" fill="#191919" opacity="0.05"/>')
line(X,Y,pts,B1)
o.append(f'<text x="{R+6}" y="{Y(pts[0][1])+4:.1f}" fill="{INK}">4.15 V full</text>')
# Panel 2: temperatures over the same hours
X,Y,L,R=panel(H+20,'Temperatures over the same hours: no room sensor, the panel is the nearest stand-in',(0,34),(15,50),range(0,35,4),[20,30,40,50],
  'Hours since unplugged','°C',lambda v:str(v),lambda v:str(v))
line(X,Y,chip_c,B2)
line(X,Y,panel_c,B1)
o.append(f'<text x="{R+6}" y="{Y(chip_c[-1][1])+4:.1f}" fill="{INK}">Chip</text>')
o.append(f'<text x="{R+6}" y="{Y(panel_c[-1][1])+4:.1f}" fill="{INK}">Panel</text>')
for a,b in [(9,14)]:
    o.append(f'<rect x="{X(a):.1f}" y="{Y(50):.1f}" width="{X(b)-X(a):.1f}" height="{Y(15)-Y(50):.1f}" fill="#191919" opacity="0.05"/>')
    o.append(f'<text x="{(X(a)+X(b))/2:.1f}" y="{Y(48):.1f}" text-anchor="middle" fill="{INK2}" font-size="11">flat at 3.9 V</text>')
# Panel 3: how far the volts stray from a smooth curve
X,Y,L,R=panel(2*H+40,'Volts minus a smooth fit (a cubic in time): does it follow the temperature?',(0,34),(-50,50),range(0,35,4),[-40,-20,0,20,40],
  'Hours since unplugged','mV',lambda v:str(v),lambda v:f'{v:+d}' if v else '0')
o.append(f'<rect x="{X(9):.1f}" y="{Y(50):.1f}" width="{X(14)-X(9):.1f}" height="{Y(-50)-Y(50):.1f}" fill="#191919" opacity="0.05"/>')
o.append(f'<line x1="{L}" x2="{R}" y1="{Y(0):.1f}" y2="{Y(0):.1f}" stroke="{INK2}"/>')
line(X,Y,dev,B1)
# Panel 4: charge vs volts
X,Y,L,R=panel(3*H+60,'The lookup table power::CURVE over each reading',(3.3,4.2),(0,100),[3.3,3.4,3.5,3.6,3.7,3.8,3.9,4.0,4.1,4.2],[0,20,40,60,80,100],
  'Volts','Charge left (share of run time)',lambda v:f'{v:.1f}',lambda v:f'{v}%')
T=pts[-1][0]
for h,v in pts: o.append(f'<circle cx="{X(v):.1f}" cy="{Y(100*(1-h/T)):.1f}" r="2" fill="#9c9c9c"/>')
line(X,Y,measured,B1)
for a,b in measured: o.append(f'<circle cx="{X(a):.1f}" cy="{Y(b):.1f}" r="4" fill="{B1}" stroke="#fff" stroke-width="2"/>')
o.append(f'<text x="{X(3.42):.1f}" y="{Y(32):.1f}" fill="{INK}">power::CURVE (blue)</text>')
o.append(f'<text x="{X(3.93):.1f}" y="{Y(45):.1f}" fill="{INK2}">Grey: each reading</text>')
o.append(f'<text x="{L}" y="{H*4+56}" fill="{INK2}" font-size="11">One cell, one run; about 60 mA awake if the cell holds its rated 2000 mAh. Data: log.csv beside this picture</text>')
o.append('</svg>')
open(out,'w').write('\n'.join(o))
