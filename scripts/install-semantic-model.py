#!/usr/bin/env python3
"""Install the optional CPU model into a chosen data directory for the compatibility embedding worker. Only pinned public assets are fetched."""
import argparse,hashlib,urllib.request,tempfile,shutil,zipfile,os
from pathlib import Path
REV='2c4055b12046f11709e9df2c122e59ffbdc2f900'
HF='https://huggingface.co/Xenova/paraphrase-multilingual-MiniLM-L12-v2/resolve/'+REV+'/'
WHEEL='https://files.pythonhosted.org/packages/48/70/ca2a4d38a5deccd98caa145581becb20c53684f451e89eb3a39915620066/onnxruntime-1.22.1-cp312-cp312-macosx_13_0_universal2.whl'
def fetch(url,dest,expected):
 with urllib.request.urlopen(url,timeout=120) as response,dest.open('wb') as f:shutil.copyfileobj(response,f)
 if hashlib.sha256(dest.read_bytes()).hexdigest()!=expected:raise ValueError('digest mismatch: '+dest.name)
def main():
 parser=argparse.ArgumentParser(description=__doc__);parser.add_argument('data_directory',type=Path);args=parser.parse_args();parent=args.data_directory.expanduser().resolve()/'models';parent.mkdir(parents=True,exist_ok=True)
 dest=parent/'multilingual-minilm'
 if dest.exists():raise SystemExit('Destination already exists. Existing model was not changed.')
 with tempfile.TemporaryDirectory(dir=parent) as tmp:
  tmp=Path(tmp);out=tmp/'model';out.mkdir()
  fetch(HF+'onnx/model_quantized.onnx',out/'model_quantized.onnx','66fc00f5f29afcaff34092e1bdd20008ca3918265a82fb9695a551e510cc4ebc')
  fetch(HF+'tokenizer.json',out/'tokenizer.json','b60b6b43406a48bf3638526314f3d232d97058bc93472ff2de930d43686fa441')
  fetch(WHEEL,tmp/'runtime.whl','a938d11c0dc811badf78e435daa3899d9af38abee950d87f3ab7430eb5b3cf5a')
  with zipfile.ZipFile(tmp/'runtime.whl') as z:
   for src,tgt in [('onnxruntime/capi/libonnxruntime.1.22.1.dylib','libonnxruntime.dylib'),('onnxruntime/LICENSE','ONNX-LICENSE.txt'),('onnxruntime/ThirdPartyNotices.txt','ONNX-ThirdPartyNotices.txt')]:
    (out/tgt).write_bytes(z.read(src))
  os.rename(out,dest)
 print(dest)
if __name__=='__main__':main()
