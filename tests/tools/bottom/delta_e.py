import sys
def lin(c):
  c/=255; return c/12.92 if c<=0.04045 else ((c+0.055)/1.055)**2.4
def lab(hx):
  r,g,b=[lin(int(hx[i:i+2],16)) for i in (1,3,5)]
  x=(0.4124*r+0.3576*g+0.1805*b)/0.95047; y=0.2126*r+0.7152*g+0.0722*b; z=(0.0193*r+0.1192*g+0.9505*b)/1.08883
  f=lambda t: t**(1/3) if t>0.008856 else 7.787*t+16/116
  return 116*f(y)-16, 500*(f(x)-f(y)), 200*(f(y)-f(z))
a=dict(l.split() for l in open(sys.argv[1])); b=dict(l.split() for l in open(sys.argv[2]))
for k in a:
  la,lb=lab(a[k]),lab(b[k]); de=sum((la[i]-lb[i])**2 for i in range(3))**0.5
  print(f"{k:7} mock {a[k]} app {b[k]} dE76 {de:5.1f}  L* {la[0]:.0f}/{lb[0]:.0f}")
