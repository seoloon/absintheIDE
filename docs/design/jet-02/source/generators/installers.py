import sys
sys.path.insert(0, '/home/claude/absinthe/gen')
from marks import mark, wordmark, lockup, icon, G

HELMET = open('/home/claude/absinthe/brand_helmet.txt').read()
OUT = '/home/claude/absinthe/project/'

def page(fname, title, w, h, body, bg='#000'):
    html = ('<!doctype html>\n<html lang="en">\n<head>\n<meta charset="utf-8">\n<title>%s</title>\n'
            '<script src="./support.js"></script>\n</head>\n<body>\n<x-dc>\n%s\n'
            '<div class="br" style="position: relative; width: %spx; height: %spx; overflow: hidden; background: %s">\n%s\n</div>\n</x-dc>\n'
            '<script type="text/x-dc" data-dc-script data-props=\'{"$preview":{"width":%s,"height":%s}}\'>\n'
            'class Component extends DCLogic {\n  renderVals() {\n    return {};\n  }\n}\n</script>\n</body>\n</html>\n') % (title, HELMET, w, h, bg, body, w, h)
    open(OUT + fname, 'w').write(html)

def slots(pid, color, size=24, sw=2.4):
    a = size * 0.39; b = size * 0.61
    return ('<svg aria-hidden="true" style="position: absolute; inset: 0; width: 100%%; height: 100%%"><defs><pattern id="%s" width="%s" height="%s" patternUnits="userSpaceOnUse">'
            '<path d="M%.1f %.1f %.1f %.1fM%.1f %.1f %.1f %.1f" stroke="%s" stroke-width="%s" stroke-linecap="round"/></pattern></defs>'
            '<rect width="100%%" height="100%%" fill="url(#%s)"/></svg>') % (
        pid, size, size, a - 1.2, b + 2, a + 1, b - 7, a + 5.8, b + 2, a + 8, b - 7, color, sw, pid)

def fade(direction, color):
    return '<div aria-hidden="true" style="position: absolute; inset: 0; background: linear-gradient(%s, %s 0%%, transparent 100%%)"></div>' % (direction, color)

# ---------- NSIS : barre latérale 164 × 314 ----------
def sidebar(h, pid):
    return '''
<div style="position: absolute; inset: 0; background: #0a0a0a"></div>
<div style="position: absolute; left: 0; right: 0; bottom: 0; height: %dpx">%s%s</div>
<div aria-hidden="true" style="position: absolute; left: 0; right: 0; bottom: 0; height: 130px; background: linear-gradient(0deg, #0a0a0a 55%%, rgba(10,10,10,0) 100%%)"></div>
<div style="position: absolute; left: 0; top: 0; bottom: 0; width: 3px; background: #b4e061"></div>
<div style="position: absolute; left: 22px; top: 24px">%s</div>
<div style="position: absolute; left: 22px; right: 16px; bottom: 26px; display: flex; flex-direction: column; gap: 8px">
  %s
  <span class="serif" style="font-size: 17px; line-height: 1; color: #e3f1cf">Code, distilled.</span>
  <span style="font-size: 9px; letter-spacing: .08em; text-transform: uppercase; color: #6e6e74; margin-top: 6px">a seoloon project</span>
</div>''' % (int(h * 0.62), slots(pid, '#171717'), fade('180deg', '#0a0a0a'), mark(44), wordmark(25))

page('Inst-NSIS-Sidebar.dc.html', 'Absinthe — NSIS, sidebar', 164, 314, sidebar(314, 'pnsb'), '#0a0a0a')

# ---------- NSIS : en-tête 150 × 57 ----------
header = '''
<div style="position: absolute; inset: 0; background: #ffffff"></div>
<div style="position: absolute; inset: 0; display: flex; align-items: center; justify-content: flex-end; padding-right: 12px">%s</div>
''' % lockup(17, '#1e2e10', '#4f7a12', 6)
page('Inst-NSIS-Header.dc.html', 'Absinthe — NSIS, header', 150, 57, header, '#fff')

# ---------- WiX : bannière 493 × 58 ----------
banner = '''
<div style="position: absolute; inset: 0; background: #ffffff"></div>
<div style="position: absolute; right: 16px; top: 0; bottom: 0; display: flex; align-items: center">%s</div>
<div style="position: absolute; left: 0; right: 0; bottom: 0; height: 2px; background: linear-gradient(90deg, transparent 40%%, #b4e061)"></div>
''' % lockup(19, '#1e2e10', '#4f7a12', 7)
page('Inst-WiX-Banner.dc.html', 'Absinthe — MSI, banner', 493, 58, banner, '#fff')

# ---------- WiX : fond de dialogue 493 × 312 ----------
dialog = '''
<div style="position: absolute; inset: 0; background: #ffffff"></div>
<div style="position: absolute; left: 0; top: 0; bottom: 0; width: 164px; overflow: hidden">%s</div>
''' % sidebar(312, 'pwdg')
page('Inst-WiX-Dialog.dc.html', 'Absinthe — MSI, dialog background', 493, 312, dialog, '#fff')

# ---------- DMG : fond 660 × 400 ----------
def arrow(color):
    return ('<svg viewBox="0 0 160 40" style="width: 160px; height: 40px" aria-hidden="true">'
            '<path d="M14 28 19 12M30 28 35 12M46 28 51 12" stroke="%s" stroke-width="4" stroke-linecap="round" opacity=".35"/>'
            '<path d="M66 20H140" stroke="%s" stroke-width="3" stroke-linecap="round" stroke-dasharray="1 9"/>'
            '<path d="M132 11l11 9-11 9" fill="none" stroke="%s" stroke-width="3.2" stroke-linecap="round" stroke-linejoin="round"/></svg>') % (color, color, color)

def dmg(dark):
    bg = '#000000' if dark else '#f5f3ea'
    ink = '#f5f5f5' if dark else '#1e2e10'
    drop = G if dark else '#4f7a12'
    muted = '#8e8e93' if dark else '#6b6a5e'
    spot = '#0f0f0f' if dark else '#ebe8da'
    spot_b = '#1f1f1f' if dark else '#e2dfcf'
    pat = '#0e0e0e' if dark else '#efecdf'
    pid = 'pdmd' if dark else 'pdml'
    return '''
<div style="position: absolute; left: 0; right: 0; bottom: 0; height: 150px">%s%s</div>
<div style="position: absolute; left: 0; right: 0; top: 36px; display: flex; justify-content: center">%s</div>
<div style="position: absolute; left: 100px; top: 90px; width: 160px; height: 160px; border-radius: 36px; background: %s; border: 1px solid %s"></div>
<div style="position: absolute; left: 400px; top: 90px; width: 160px; height: 160px; border-radius: 36px; background: %s; border: 1px solid %s"></div>
<div style="position: absolute; left: 250px; top: 150px">%s</div>
<div style="position: absolute; left: 0; right: 0; top: 292px; text-align: center; font-size: 14px; color: %s">Drag Absinthe to the Applications folder</div>
<div style="position: absolute; left: 24px; right: 24px; bottom: 18px; display: flex; justify-content: space-between; font-size: 10px; letter-spacing: .08em; text-transform: uppercase; color: %s"><span class="serif" style="font-size: 14px; letter-spacing: 0; text-transform: none; color: %s">Code, distilled.</span><span>a seoloon project</span></div>
''' % (slots(pid, pat, 24, 2.4), fade('180deg', bg),
       lockup(26, ink, drop, 10), spot, spot_b, spot, spot_b, arrow(drop), ink, muted, ink)

page('Inst-DMG-Light.dc.html', 'Absinthe — DMG, light background', 660, 400, dmg(False), '#f5f3ea')
page('Inst-DMG-Dark.dc.html', 'Absinthe — DMG, dark background', 660, 400, dmg(True), '#000')

# ---------- Vue d'ensemble ----------
WIN = "font-family: 'Segoe UI', 'Segoe UI Variable', system-ui, sans-serif; color: #1a1a1a"

def win_frame(title, inner, w, h):
    return ('<div style="width: %dpx; border-radius: 8px; overflow: hidden; background: #f3f3f3; box-shadow: 0 24px 60px -12px rgba(0,0,0,.7), 0 0 0 1px rgba(255,255,255,.08); %s">'
            '<div style="height: 32px; display: flex; align-items: center; gap: 8px; padding-left: 10px; background: #f3f3f3; font-size: 12px">%s<span>%s</span><span style="flex: 1"></span>'
            '<span style="width: 46px; text-align: center; color: #555">—</span><span style="width: 46px; text-align: center; color: #555">✕</span></div>'
            '<div style="position: relative; height: %dpx; background: #fff">%s</div></div>') % (w, WIN, mark(16, '#1e2e10', '#4f7a12'), title, h, inner)

def win_buttons(primary, others):
    btn = '<span style="height: 26px; padding: 0 16px; display: inline-flex; align-items: center; border-radius: 4px; border: 1px solid %s; background: %s; color: %s; font-size: 12px">%s</span>'
    out = ''.join(btn % ('#c8c8c8', '#fdfdfd', '#1a1a1a', o) for o in others)
    out += btn % ('#4f7a12', '#4f7a12', '#fff', primary)
    return out

nsis_welcome = win_frame('Absinthe Setup', '''
<div style="position: absolute; left: 0; top: 0"><dc-import name="Inst-NSIS-Sidebar" hint-size="164px,314px"></dc-import></div>
<div style="position: absolute; left: 182px; right: 20px; top: 18px; display: flex; flex-direction: column; gap: 12px">
  <span style="font-size: 17px; font-weight: 600">Welcome to Absinthe Setup</span>
  <span style="font-size: 12px; line-height: 1.55; color: #333">This wizard installs Absinthe 0.1.0 on your computer. Close other applications before continuing.</span>
  <span style="font-size: 12px; line-height: 1.55; color: #333">Click Next to continue.</span>
</div>
<div style="position: absolute; left: 0; right: 0; top: 314px; bottom: 0; border-top: 1px solid #dcdcdc; background: #f3f3f3; display: flex; align-items: center; justify-content: flex-end; gap: 8px; padding: 0 12px">%s</div>
''' % win_buttons('Next', ['Cancel']), 497, 360)

nsis_dir = win_frame('Absinthe Setup', '''
<div style="position: absolute; left: 0; right: 0; top: 0; height: 57px; background: #fff; border-bottom: 1px solid #dcdcdc">
  <div style="position: absolute; left: 14px; top: 10px; display: flex; flex-direction: column; gap: 3px"><span style="font-size: 12.5px; font-weight: 600">Install location</span><span style="font-size: 11.5px; color: #444">Choose where to install Absinthe.</span></div>
  <div style="position: absolute; right: 0; top: 0"><dc-import name="Inst-NSIS-Header" hint-size="150px,57px"></dc-import></div>
</div>
<div style="position: absolute; left: 22px; right: 22px; top: 82px; display: flex; flex-direction: column; gap: 12px; font-size: 12px; color: #333">
  <span>Absinthe will be installed in the following folder.</span>
  <div style="display: flex; gap: 8px"><span style="flex: 1; height: 26px; border: 1px solid #c8c8c8; border-radius: 4px; display: flex; align-items: center; padding: 0 8px; font-family: Consolas, monospace; font-size: 11.5px">C:\\Users\\Antoine\\AppData\\Local\\Absinthe</span><span style="height: 26px; padding: 0 12px; display: inline-flex; align-items: center; border: 1px solid #c8c8c8; border-radius: 4px; background: #fdfdfd">Browse…</span></div>
  <span style="color: #666">Space required: 18.4 MB</span>
</div>
<div style="position: absolute; left: 0; right: 0; bottom: 0; height: 46px; border-top: 1px solid #dcdcdc; background: #f3f3f3; display: flex; align-items: center; justify-content: flex-end; gap: 8px; padding: 0 12px">%s</div>
''' % win_buttons('Install', ['Back', 'Cancel']), 497, 360)

msi = win_frame('Absinthe Setup', '''
<div style="position: absolute; left: 0; top: 0"><dc-import name="Inst-WiX-Dialog" hint-size="493px,312px"></dc-import></div>
<div style="position: absolute; left: 182px; right: 20px; top: 24px; display: flex; flex-direction: column; gap: 12px">
  <span style="font-size: 16px; font-weight: 600">Welcome to the Absinthe Setup Wizard</span>
  <span style="font-size: 12px; line-height: 1.55; color: #333">The Setup Wizard will install Absinthe on your computer. Click Next to continue or Cancel to exit.</span>
</div>
<div style="position: absolute; left: 0; right: 0; top: 312px; bottom: 0; border-top: 1px solid #dcdcdc; background: #f3f3f3; display: flex; align-items: center; justify-content: flex-end; gap: 8px; padding: 0 12px">%s</div>
''' % win_buttons('Next', ['Back', 'Cancel']), 493, 356)

msi_banner = win_frame('Absinthe Setup', '''
<div style="position: absolute; left: 0; top: 0"><dc-import name="Inst-WiX-Banner" hint-size="493px,58px"></dc-import></div>
<div style="position: absolute; left: 14px; top: 10px; display: flex; flex-direction: column; gap: 3px"><span style="font-size: 12.5px; font-weight: 600">Destination folder</span><span style="font-size: 11.5px; color: #444">Click Next to install to the default folder.</span></div>
<div style="position: absolute; left: 0; right: 0; top: 58px; border-top: 1px solid #dcdcdc"></div>
<div style="position: absolute; left: 22px; right: 22px; top: 82px; font-size: 12px; color: #333; display: flex; flex-direction: column; gap: 10px"><span>Install Absinthe to:</span><span style="font-family: Consolas, monospace; font-size: 11.5px">C:\\Program Files\\Absinthe\\</span><span style="color: #4f7a12; text-decoration: underline">Change…</span></div>
<div style="position: absolute; left: 0; right: 0; bottom: 0; height: 44px; border-top: 1px solid #dcdcdc; background: #f3f3f3; display: flex; align-items: center; justify-content: flex-end; gap: 8px; padding: 0 12px">%s</div>
''' % win_buttons('Next', ['Back', 'Cancel']), 493, 356)

folder = ('<svg viewBox="0 0 100 80" style="width: 100px; height: 80px" aria-hidden="true"><path d="M6 14a6 6 0 0 1 6-6h24l8 8h44a6 6 0 0 1 6 6v46a6 6 0 0 1-6 6H12a6 6 0 0 1-6-6Z" fill="#5aa9e6"/>'
          '<path d="M6 26h88v42a6 6 0 0 1-6 6H12a6 6 0 0 1-6-6Z" fill="#7cc0f2"/><path d="M50 36l-14 26h28Z" fill="none" stroke="#fff" stroke-width="3.5" stroke-linejoin="round" opacity=".9"/></svg>')

def dmg_window(name, label_color):
    return ('<div style="width: 660px; border-radius: 12px; overflow: hidden; box-shadow: 0 30px 70px -14px rgba(0,0,0,.8), 0 0 0 1px rgba(255,255,255,.1)">'
            '<div style="height: 28px; background: #e8e6e1; display: flex; align-items: center; gap: 8px; padding-left: 12px; font-family: -apple-system, system-ui, sans-serif; font-size: 12.5px; color: #333">'
            '<span style="width: 12px; height: 12px; border-radius: 99px; background: #ff5f57"></span><span style="width: 12px; height: 12px; border-radius: 99px; background: #febc2e"></span><span style="width: 12px; height: 12px; border-radius: 99px; background: #28c840"></span>'
            '<span style="flex: 1; text-align: center; margin-right: 60px; font-weight: 600">Absinthe 0.1.0</span></div>'
            '<div style="position: relative; height: 400px"><dc-import name="%s" hint-size="660px,400px"></dc-import>'
            '<div style="position: absolute; left: 130px; top: 120px; width: 100px; display: flex; flex-direction: column; align-items: center; gap: 8px">%s<span style="font-family: -apple-system, system-ui, sans-serif; font-size: 12px; color: %s">Absinthe</span></div>'
            '<div style="position: absolute; left: 430px; top: 130px; width: 100px; display: flex; flex-direction: column; align-items: center; gap: 8px">%s<span style="font-family: -apple-system, system-ui, sans-serif; font-size: 12px; color: %s">Applications</span></div>'
            '</div></div>') % (name, icon(100, 22), label_color, folder, label_color)

def spec(file, size, key):
    return ('<tr><td style="padding: 9px 12px 9px 0; border-bottom: 1px solid #1f1f1f; white-space: nowrap">%s</td><td class="mono" style="padding: 9px 12px 9px 0; white-space: nowrap; border-bottom: 1px solid #1f1f1f; font-size: 12px; color: #b4e061">%s</td>'
            '<td class="mono" style="padding: 9px 0; border-bottom: 1px solid #1f1f1f; font-size: 11.5px; color: #8e8e93">%s</td></tr>') % (file, size, key)

overview = '''
<div style="display: flex; align-items: center; gap: 16px; padding: 48px 72px 0">
  <span class="mono" style="font-size: 12px; color: #b4e061">07</span><span class="lbl">Installers</span>
  <span style="flex: 1; height: 1px; background: #1f1f1f"></span>%s
</div>
<div style="padding: 28px 72px 0; display: flex; align-items: flex-end; gap: 48px">
  <h1 style="margin: 0; font-size: 40px; font-weight: 600; letter-spacing: -.02em; line-height: 1.1">First impressions <span class="serif" style="font-size: 48px; color: #e3f1cf">are distilled too.</span></h1>
  <p style="margin: 0; max-width: 460px; font-size: 14px; line-height: 1.6; color: #8e8e93">Images for the Windows installers (NSIS and MSI) and the macOS DMG background, at the exact size Tauri expects. Each image has its own board; here they are shown in place.</p>
</div>
<div style="padding: 36px 72px 0; display: flex; gap: 40px; align-items: flex-start">
  <div style="display: flex; flex-direction: column; gap: 12px"><span class="lbl">Windows · NSIS (.exe) · welcome</span>%s</div>
  <div style="display: flex; flex-direction: column; gap: 12px"><span class="lbl">Windows · NSIS (.exe) · inner pages</span>%s</div>
</div>
<div style="padding: 44px 72px 0; display: flex; gap: 40px; align-items: flex-start">
  <div style="display: flex; flex-direction: column; gap: 12px"><span class="lbl">Windows · MSI (WiX) · welcome</span>%s</div>
  <div style="display: flex; flex-direction: column; gap: 12px"><span class="lbl">Windows · MSI (WiX) · inner pages</span>%s</div>
</div>
<div style="padding: 44px 72px 0; display: flex; gap: 40px; align-items: flex-start">
  <div style="display: flex; flex-direction: column; gap: 12px"><span class="lbl">macOS · DMG · light background</span>%s</div>
  <div style="display: flex; flex-direction: column; gap: 12px"><span class="lbl">macOS · DMG · dark background</span>%s</div>
</div>
<p style="margin: 18px 72px 0; font-size: 12px; line-height: 1.55; color: #8e8e93; max-width: 900px">Finder draws icon names in black in Light appearance and in white in Dark appearance, and a DMG background doesn't change with the appearance. So the light background reads well in Light appearance (the macOS default) and the dark one in Dark appearance: only one of the two ships. Icons sit at Tauri's default positions: app at (180, 170), Applications at (480, 170).</p>
  <div style="padding: 40px 72px 0; display: flex; flex-direction: column; gap: 12px; max-width: 1100px">
    <span class="lbl">Files and Tauri settings</span>
    <table style="width: 100%%; border-collapse: collapse; text-align: left; font-size: 13px">
      <tbody>
      %s%s%s%s%s%s
      </tbody>
    </table>
    <p style="margin: 4px 0 0; font-size: 12px; line-height: 1.55; color: #8e8e93">Windows: 24-bit BMP, no transparency. DMG: PNG, plus a @2x version for Retina displays.</p>
  </div>
''' % (lockup(14, '#8e8e93', '#8e8e93'), nsis_welcome, nsis_dir,
       msi, msi_banner, dmg_window('Inst-DMG-Light', '#1a1a1a'), dmg_window('Inst-DMG-Dark', '#f5f5f5'),
       spec('NSIS sidebar', '164 × 314', 'nsis.sidebarImage'),
       spec('NSIS header', '150 × 57', 'nsis.headerImage<br>nsis.uninstallerHeaderImage'),
       spec('MSI banner', '493 × 58', 'wix.bannerPath'),
       spec('MSI dialog background', '493 × 312', 'wix.dialogImagePath'),
       spec('DMG background', '660 × 400 · @2x', 'macOS.dmg.background'),
       spec('Installer icons', '.ico', 'nsis.installerIcon<br>nsis.uninstallerIcon'))
page('Inst-Overview.dc.html', 'Absinthe — installers', 1520, 2000, overview)
print('ok')
