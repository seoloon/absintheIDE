# python col.py x y0 y1 : color transitions down column x in tauri-file and gpui-file (client coords)
import sys
from PIL import Image
x,y0,y1=map(int,sys.argv[1:4]); pre=sys.argv[4] if len(sys.argv)>4 else 'file'
for n,dx in (('tauri',0),('gpui',8)):
    im=Image.open(f'D:/DEV/_build/scratch/out/{n}-{pre}.png').convert('RGB'); last=None; out=[]
    for y in range(y0,y1):
        p=im.getpixel((x+dx,y))
        if p!=last: out.append(f'{y}:{p[0]:02x}{p[1]:02x}{p[2]:02x}'); last=p
    print(n,' '.join(out))
