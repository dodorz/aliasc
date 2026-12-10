use crate::{backend::Generated, Compilation};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{env, fs, io, path::{Path, PathBuf}};

#[derive(Serialize)] struct Manifest<'a> { compiler: Compiler, target: &'a crate::Context, source: &'a Path, includes: Vec<&'a Path>, alias_local: Option<&'a Path>, shortcut_map: Option<&'a Path>, inputs: &'a [crate::resolver::TrackedInput], outputs: Vec<Output> }
#[derive(Serialize)] struct Compiler { path: PathBuf, version: String }
#[derive(Serialize)] struct Output { path: PathBuf, content_hash: String }

/// Placeholder the cmd backend writes next to its runtime script. The output
/// path is only known here, so every generated file is rewritten once it is.
const RUNTIME_PLACEHOLDER: &str = "%~dp0aliasc-runtime.cmd";
const RUNTIME_SIBLING: &str = "aliasc-runtime.cmd";

pub fn write_outputs(output:&Path, model:&Compilation, generated:Generated)->io::Result<()> {
    let output=if output.is_absolute(){output.to_path_buf()}else{env::current_dir()?.join(output)};
    let dir=output.parent().unwrap_or(Path::new(".")).to_path_buf();
    let crlf=matches!(model.context.shell,crate::context::Shell::Cmd);
    // The batch macros need an absolute runtime path: `%~dp0` is only valid
    // inside a batch file, and the macro file is expanded by doskey instead.
    let runtime=generated.siblings.iter()
        .find(|(name,_)|name.as_os_str()==RUNTIME_SIBLING)
        .map(|(name,_)|dir.join(name));
    let rewrite=|text:String|->String{
        match &runtime {
            Some(path)=>{
                let quoted=path.to_string_lossy().replace('"',"\\\"");
                text.replace(RUNTIME_PLACEHOLDER,&quoted)
            }
            None=>text,
        }
    };
    let normalize=|text:String|->String{
        let text=rewrite(text);
        if crlf { normalize_crlf(&text) } else { text }
    };
    let primary=normalize(generated.primary);
    write_atomic(&output,&primary)?;
    let mut outputs=vec![Output{path:output.clone(),content_hash:hash(&primary)}];
    for (name,text) in generated.siblings {
        let path=dir.join(name);
        let text=normalize(text);
        write_atomic(&path,&text)?;
        outputs.push(Output{path,content_hash:hash(&text)});
    }
    let manifest=Manifest{compiler:Compiler{path:env::current_exe().unwrap_or_else(|_|PathBuf::from("aliasc")),version:env!("ALIASC_VERSION").into()},target:&model.context,source:&model.source,includes:model.includes.iter().map(|x|x.as_path()).collect(),alias_local:model.local_path.as_deref(),shortcut_map:model.shortcut_map.as_deref(),inputs:&model.tracked_inputs,outputs};
    let data=serde_json::to_vec_pretty(&manifest).expect("serializable manifest");
    let mut p=output.as_os_str().to_owned();
    p.push(".manifest.json");
    write_atomic(Path::new(&p),std::str::from_utf8(&data).expect("json utf8"))
}
fn write_atomic(path:&Path,text:&str)->io::Result<()> { let parent=path.parent().unwrap_or(Path::new("."));fs::create_dir_all(parent)?;let temp=parent.join(format!(".{}.{}.tmp",path.file_name().and_then(|x|x.to_str()).unwrap_or("aliasc"),std::process::id()));fs::write(&temp,text)?;match fs::rename(&temp,path){Ok(())=>Ok(()),Err(e)=>{let _=fs::remove_file(path);fs::rename(temp,path).map_err(|_|e)}} }
fn hash(s:&str)->String{format!("{:x}",Sha256::digest(s.as_bytes()))}
fn normalize_crlf(text:&str)->String{text.replace("\r\n","\n").replace('\n',"\r\n")}
