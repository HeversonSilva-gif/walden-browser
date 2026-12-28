//! Only numeric coordinates, IDs and times are interpolated into these scripts.
//! The original media element is never replaced and its URL never leaves the page.
pub fn video_at(x: f64, y: f64) -> String {
    format!(
        r#"(() => {{
        const list = Array.from(document.querySelectorAll('video'));
        let found = -1, smallest = Infinity;
        list.forEach((v,index) => {{
            const r = v.getBoundingClientRect();
            const area = r.width * r.height;
            if (area > 0 && area < smallest && {x} >= r.left && {x} <= r.right &&
                {y} >= r.top && {y} <= r.bottom && getComputedStyle(v).visibility === 'visible') {{
                smallest = area; found = index;
            }}
        }});
        return found;
    }})()"#
    )
}

pub fn float(index: u32) -> String {
    format!(
        r#"(() => {{
        const v = document.querySelectorAll('video')[{index}];
        if (!v || document.getElementById('walden-pip-style')) return false;
        const style = document.createElement('style');
        style.id = 'walden-pip-style';
        v.setAttribute('data-walden-pip', v.controls ? 'controls' : 'plain');
        v.controls = true;
        let node = v.parentElement;
        while (node) {{ node.setAttribute('data-walden-path', ''); node = node.parentElement; }}
        style.textContent = 'html, body {{ margin:0!important; overflow:hidden!important; background:black!important }}' +
          '[data-walden-path] {{ transform:none!important; filter:none!important; perspective:none!important; contain:none!important; clip-path:none!important; opacity:1!important; position:static!important; visibility:hidden!important }}' +
          'video[data-walden-pip] {{ display:block!important; visibility:visible!important; position:fixed!important; left:0!important; top:0!important; z-index:2147483647!important; width:100vw!important; height:100vh!important; max-width:none!important; max-height:none!important; border-radius:0!important; object-fit:contain!important; background:#050709!important; padding:0!important; margin:0!important; transform:none!important }}';
        (document.head || document.documentElement).appendChild(style);
        if (v.paused) v.play().catch(()=>{{}});
        return true;
    }})()"#
    )
}

pub const RESTORE: &str = r#"(() => {
    const v = document.querySelector('video[data-walden-pip]');
    if (v) {
        v.controls = v.getAttribute('data-walden-pip') === 'controls';
        v.removeAttribute('data-walden-pip');
    }
    document.querySelectorAll('[data-walden-path]').forEach(e => e.removeAttribute('data-walden-path'));
    document.getElementById('walden-pip-style')?.remove();
})()"#;

pub fn control(index: u32, mute: bool) -> String {
    let action = if mute {
        "v.muted = !v.muted"
    } else {
        "v.paused ? v.play().catch(()=>{}) : v.pause()"
    };
    format!(
        "(() => {{const v = document.querySelector('video[data-walden-pip]') || document.querySelectorAll('video')[{index}]; if(v) {{ {action}; }} }})()"
    )
}

pub fn position(index: Option<u32>) -> String {
    let target = index
        .map(|ix| format!("list[{ix}]"))
        .unwrap_or_else(|| "list.find(v=>!v.paused) || list[0]".into());
    format!(
        r#"(() => {{
      const list=Array.from(document.querySelectorAll('video'));
      const player=document.querySelector('video[data-walden-pip]') || {target};
      return [window.scrollY, player ? player.currentTime : -1];
    }})()"#
    )
}

pub fn seek(y: u32, time: Option<f64>) -> String {
    let time = time.filter(|t| t.is_finite() && *t >= 0.).unwrap_or(-1.);
    format!(
        r#"(() => {{
        window.scrollTo(0,{y});
        const v=document.querySelector('video[data-walden-pip]') || document.querySelector('video');
        if (!v || {time}<0) return;
        const seek=()=>{{v.currentTime={time};}};
        if(v.readyState>=1) seek();
        else v.addEventListener('loadedmetadata',seek,{{once:true}});
    }})()"#
    )
}

pub fn timestamp(t: f64) -> String {
    let s = t.max(0.) as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s % 3600 / 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn note_times() {
        assert_eq!(super::timestamp(134.92), "2:14");
        assert_eq!(super::timestamp(7205.), "2:00:05");
    }
}
