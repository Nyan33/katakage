"""Regenerate the small, deterministically named Japanese fixture face (SIL OFL)."""
import argparse
from pathlib import Path
from fontTools import subset
from fontTools.ttLib import TTFont

parser=argparse.ArgumentParser()
parser.add_argument("upstream_ttc",type=Path)
parser.add_argument("output",type=Path,nargs="?",default=Path("assets/katakage-local-japanese.otf"))
args=parser.parse_args()
font=TTFont(args.upstream_ttc,fontNumber=0,recalcTimestamp=False)
if font["name"].getDebugName(1)!="Noto Sans CJK JP" or not font["name"].getDebugName(5).startswith("Version 2.004"):
    parser.error("Expected Japanese face zero of Noto Sans CJK Regular 2.004.")
kana=set(range(0x3000,0x3100)) | set(range(0x31f0,0x3200)) | set(range(0xFF61,0xFFA0))
examples="片陰日本語文章漢字光影部屋窓夕暮街見読込静景色朝夜音時分曜日曜新旧画面予定設定検索表紙本雨雪工場風山川森花空月星水雲電気選択表示人子大学校遊道実験学習色名大大小中原右左週電車京都東京大阪鳥猫犬狐番組会話文書開閉開始終止駅線何文字世界平和声歌写真紙赤青白黒黄色緑帳計算図書地図語音旅音楽民衆台手ひらがなカタカナ"
opt=subset.Options()
opt.name_IDs=["*"]
opt.name_languages=["*"]
opt.notdef_outline=True
builder=subset.Subsetter(options=opt)
builder.populate(unicodes=kana | set(range(0x20, 0x7f)) | set(map(ord,examples)) | {0xFFFD})
builder.subset(font)
full="Katakage Local Japanese"
ps="KatakageLocalJapanese-Regular"
values={1:full,2:"Regular",3:ps,4:full,6:ps,16:full,17:"Regular",18:full,20:ps,21:full,22:"Regular",25:ps}
for name in font["name"].names:
    if name.nameID in values:
        name.string=values[name.nameID].encode(name.getEncoding(),errors="strict")
cff=font["CFF "].cff
cff.fontNames[0]=ps
cff[0].FullName=full
cff[0].FamilyName=full
args.output.parent.mkdir(parents=True,exist_ok=True)
font.save(args.output,reorderTables=True)
print(f"{args.output}: {len(font.getBestCmap())} mapped characters; {args.output.stat().st_size} bytes")
