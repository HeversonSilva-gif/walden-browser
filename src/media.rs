//! Only numeric coordinates, IDs and times are interpolated into these scripts.
//! The original media element is never replaced and its URL never leaves the page.
pub fn video_at(x: f64, y: f64, ticket: u64) -> String {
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
        if (found >= 0) {{
            const v = list[found];
            v[Symbol.for('walden.video.hit')] = {{ ticket: '{ticket}', source: v.currentSrc }};
        }}
        return found;
    }})()"#
    )
}

// A context menu can outlive a DOM reorder. Resolve the very same node
// and source or do nothing. The source itself stays inside the document.
fn marked(hit: u64) -> String {
    format!(
        "Array.from(document.querySelectorAll('video')).find(el => {{ const mark=el[Symbol.for('walden.video.hit')]; return mark && mark.ticket==='{hit}' && mark.source===el.currentSrc; }})"
    )
}

pub fn float(hit: u64, ticket: u64) -> String {
    let target = marked(hit);
    format!(
        r#"(() => {{
        const v = {target};
        if (!v || document.getElementById('walden-pip-style') ||
            document.querySelector('[data-walden-pip],[data-walden-path],[data-walden-player]')) return false;
        const style = document.createElement('style');
        style.id = 'walden-pip-style';
        style.dataset.waldenPlayer = '{ticket}';
        v.dataset.waldenPlayer = '{ticket}';
        v.setAttribute('data-walden-pip', v.controls ? 'controls' : 'plain');
        v.controls = true;
        let node = v.parentElement;
        while (node) {{ node.setAttribute('data-walden-path', '{ticket}'); node = node.parentElement; }}
        style.textContent = 'html, body {{ margin:0!important; overflow:hidden!important; background:black!important }}' +
          '[data-walden-path] {{ transform:none!important; filter:none!important; perspective:none!important; contain:none!important; clip-path:none!important; opacity:1!important; position:static!important; visibility:hidden!important }}' +
          'video[data-walden-pip] {{ display:block!important; visibility:visible!important; position:fixed!important; left:0!important; top:0!important; z-index:2147483647!important; width:100vw!important; height:100vh!important; max-width:none!important; max-height:none!important; border-radius:0!important; object-fit:contain!important; background:#050709!important; padding:0!important; margin:0!important; transform:none!important }}';
        (document.head || document.documentElement).appendChild(style);
        if (v.paused) v.play().catch(()=>{{}});
        return true;
    }})()"#
    )
}

pub fn restore(ticket: u64) -> String {
    format!(
        r#"(() => {{
        const v = document.querySelector('video[data-walden-player="{ticket}"]');
        if (v) {{
            v.controls = v.getAttribute('data-walden-pip') === 'controls';
            v.removeAttribute('data-walden-pip');
            v.removeAttribute('data-walden-player');
        }}
        document.querySelectorAll('[data-walden-path="{ticket}"]').forEach(e => e.removeAttribute('data-walden-path'));
        document.querySelector('style#walden-pip-style[data-walden-player="{ticket}"]')?.remove();
    }})()"#
    )
}

pub fn control(hit: Option<u64>, mute: bool) -> String {
    let target = hit
        .map(marked)
        .unwrap_or_else(|| "document.querySelector('video[data-walden-pip]')".into());
    let action = if mute {
        "v.muted = !v.muted"
    } else {
        "v.paused ? v.play().catch(()=>{}) : v.pause()"
    };
    format!("(() => {{const v = {target}; if(v) {{ {action}; }} }})()")
}

pub fn position(hit: Option<u64>) -> String {
    let target = if let Some(hit) = hit {
        marked(hit)
    } else {
        "document.querySelector('video[data-walden-pip]') || list.find(v=>!v.paused) || list[0]"
            .into()
    };
    format!(
        r#"(() => {{
      const list=Array.from(document.querySelectorAll('video'));
      const player={target};
      if (!player) return [window.scrollY, -1, -1];
      const key=Symbol.for('walden.video.slot');
      let next=document[key] || 0;
      for (const el of list) {{
          if (!el[key] || el[key].source!==el.currentSrc)
              el[key]={{slot:next++, source:el.currentSrc}};
      }}
      document[key]=next;
      return [window.scrollY, player.currentTime, player[key].slot];
    }})()"#
    )
}

// Leaving or suspending can discard a changed form, a call or playback.
// The page compares each control with its own start value and returns only
// a report. Field text, passwords and file names stay inside the document.
// 16 is a clean page. Blood decides whether an unknown form counts as changed.
pub fn inspect() -> String {
    format!(
        r#"(() => {{
        const sample = {};
        try {{
            const elements = document.querySelectorAll('*');
            if (elements.length > 20000) return [...sample, 8];
            for (const el of elements) {{
                // Shadow roots and custom elements cannot be compared reliably.
                if (el.shadowRoot || el.localName.includes('-')) return [...sample, 8];
            }}
            let form = document.designMode === 'on' ? 2 : 0;
            for (const el of document.querySelectorAll('input,textarea,select,[contenteditable]')) {{
                const name = el.localName;
                if (name === 'select') {{
                    for (const option of el.options || []) if (!!option.selected !== !!option.defaultSelected) form = 1;
                }} else if (name === 'textarea' && el.value !== el.defaultValue) form = 1;
                else if (name === 'input') {{
                    const type = String(el.type || 'text').toLowerCase();
                    if (type === 'checkbox' || type === 'radio') {{ if (!!el.checked !== !!el.defaultChecked) form = 1; }}
                    else if (type === 'file') {{ if (el.files && el.files.length) form = 1; }}
                    else if (type !== 'hidden' && type !== 'button' && type !== 'submit' && type !== 'reset' && type !== 'image' && el.value !== el.defaultValue) form = 1;
                }} else if (String(el.getAttribute('contenteditable') || 'true').toLowerCase() !== 'false' && form === 0) form = 2;
            }}
            const playing = Array.from(document.querySelectorAll('audio,video')).some(
                el => (!el.paused && !el.ended) || el.srcObject != null);
            const embedded = !!document.querySelector('iframe,frame,object,embed');
            return [...sample, 16 + form + 4 * Number(playing) + 8 * Number(embedded)];
        }} catch (e) {{ return [...sample, 8]; }}
    }})()"#,
        position(None)
    )
}

pub fn valid_time(t: f64) -> bool {
    t.is_finite() && t >= 0.
}

pub fn seek(y: u32, time: Option<f64>, video: Option<u32>) -> String {
    // A saved ordinal alone cannot identify one of several videos after a
    // reload. On the original page the per-element slot survives DOM moves.
    let slot = video.map_or(-1, i64::from);
    let time = time.filter(|t| valid_time(*t)).unwrap_or(-1.);
    format!(
        r#"(() => {{
        window.scrollTo(0,{y});
        if ({time}<0) return;
        const list=document.querySelectorAll('video'), key=Symbol.for('walden.video.slot');
        const known=Boolean(document[key]) && {slot}>=0;
        const matches=v=>v[key] && v[key].slot==={slot} && v[key].source===v.currentSrc;
        const v=known ? Array.from(list).find(matches)
            : list.length===1 && {slot}<=0 ? list[0] : null;
        if (!v) return;
        const seek=()=>{{
            if (!v.isConnected || (known && !matches(v))) return;
            if (!known && document.querySelectorAll('video').length!==1) return;
            v.currentTime={time};
        }};
        if(v.readyState>=1) seek();
        else v.addEventListener('loadedmetadata',seek,{{once:true}});
    }})()"#
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn negative_and_nonfinite_times_are_not_resume_targets() {
        for invalid in [-1., f64::NAN, f64::NEG_INFINITY, f64::INFINITY] {
            assert_eq!(crate::model::board::seconds(Some(invalid)), u64::MAX);
            assert_eq!(
                super::seek(3, Some(invalid), None),
                super::seek(3, None, None)
            );
        }
        assert_eq!(crate::model::board::seconds(Some(0.)), 0);
    }
    #[test]
    fn note_times() {
        use crate::model::board;
        let mut cache = board::Cache::default();
        for (seconds, expected) in [(134.92, "2:14"), (7205., "2:00:05")] {
            let state = board::State {
                panel: 1,
                space: 1,
                source_space: 1,
                source_seconds: board::seconds(Some(seconds)),
                ..Default::default()
            };
            let doc = cache.document(state, "", "").unwrap();
            let source = doc
                .rows
                .iter()
                .find(|r| r.widget == 8 && r.action == 1)
                .unwrap();
            assert_eq!(doc.text(source.label), expected);
        }
    }
}
