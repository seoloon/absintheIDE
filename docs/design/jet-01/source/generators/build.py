import sys,re
h=open('helmet.txt').read();hd=open('header.txt').read();ft=open('footer.txt').read();rail=open('rail.txt').read()
for arg in sys.argv[1:]:
    n,_,act=arg.partition(':')
    s=open('src/'+n).read().replace('@@HELMET@@',h).replace('@@HEADER@@',hd).replace('@@FOOTER@@',ft)
    r=rail
    if act: r=r.replace('class="rb" href="%s"'%act,'class="rb on" href="%s"'%act).replace('class="rb" aria-label="%s"'%act,'class="rb on" aria-label="%s"'%act)
    s=s.replace('@@RAIL@@',r)
    open('project/'+n,'w').write(s)
