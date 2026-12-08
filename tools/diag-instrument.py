import re,sys
p=sys.argv[1]
s=open(p,encoding='utf-8').read()
def inst(fn, ret):
    global s
    start=s.index(fn)
    # find function body end: next "\n}\n" at column 0 after start
    end=s.index("\n}\n", start)
    body=s[start:end]
    n=[0]
    def rep(m):
        n[0]+=1
        return f'{{ eprintln!("peer-check {fn.split("(")[0].split()[-1]} #{n[0]}"); {ret} }}'
    body=re.sub(r'\b'+re.escape(ret), lambda m: rep(m), body)
    s=s[:start]+body+s[end:]
inst("fn verify_pipe_server_peer(", "return false;")
inst("    pub fn connect_exact(", "return None;")
open(p,'w',encoding='utf-8').write(s)
s=open(p,encoding='utf-8').read()
s=s.replace("""    executable_files_match(
        filled.executable_file_volume_serial_number,""","""    eprintln!("peer-check paths server={server_final_path} expected={expected_final_path} links={}/{}", filled.executable_file_number_of_links, expected.number_of_links);
    executable_files_match(
        filled.executable_file_volume_serial_number,""",1)
open(p,'w',encoding='utf-8').write(s)
