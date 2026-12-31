//! Read only ordinary text nodes on explicit request. Queries never enter a
//! page script. Only snapshot IDs and DOM offsets go back into the renderer.
use super::*;

impl Page {
    pub fn locate_text(&self, ticket: u64) {
        let script = format!(
            r#"(() => {{
            if (!document.body || document.designMode === 'on') return null;
            const key=Symbol.for('walden.text.ranges'), spans=[];
            let text='', partial=false, budget=8192;
            const barrier=()=>{{ if (text && text.length<65536 && !text.endsWith('\x00')) text+='\x00'; }};
            function visit(node,depth) {{
                if (--budget<0 || depth>64 || text.length>=65536 || spans.length>=2048) {{
                    partial=true;
                    return;
                }}
                if (node.nodeType===3) {{
                    const piece=node.data.slice(0,65536-text.length);
                    if (piece) spans.push([node,text.length,text.length+piece.length]);
                    text+=piece;
                    if (piece.length!==node.length) partial=true;
                    return;
                }}
                if (node.nodeType!==1) return;
                if (node.matches('form,input,textarea,select,option,button,script,style,template,noscript,iframe,object,embed,canvas,video,audio,svg,[contenteditable],[hidden],[inert],[aria-hidden="true"],[role="textbox"]')) {{
                    barrier();
                    return;
                }}
                const style=getComputedStyle(node);
                if (style.display==='none' || style.visibility!=='visible' || style.opacity==='0') {{
                    barrier();
                    return;
                }}
                const block=style.display!=='inline' && style.display!=='contents' || node.localName==='br';
                if (block) barrier();
                for (let child=node.firstChild; child && !partial; child=child.nextSibling) visit(child,depth+1);
                if (block) barrier();
            }}
            visit(document.body,0);
            document[key]={{id:"{ticket}",spans,text}};
            return [text,partial];
        }})()"#
        );
        let now_ns = model::clock_ns();
        self.query(script, move |id, generation, value| {
            let mut result = 0;
            let mut text = String::new();
            if let JSValue::Array(mut fields) = value
                && let Some(JSValue::Boolean(partial)) = fields.pop()
                && let Some(JSValue::String(s)) = fields.pop()
                && fields.is_empty()
                && s.len() <= 196608
            {
                text = s;
                result = if partial { 2 } else { 1 };
            }
            Wake::Located(
                model::locate::Event {
                    kind: 118,
                    id,
                    generation,
                    ticket,
                    result,
                    // A hora é a do pedido, capturada antes do envio: uma
                    // resposta atrasada da página é recusada no gate, não
                    // revalidada com carimbo novo.
                    now_ns,
                    ..Default::default()
                },
                text,
            )
        });
    }

    pub fn locate_range(&self, snapshot: u64, ticket: u64, start: u32, end: u32) {
        let script = format!(
            r#"(() => {{
            const d=document[Symbol.for('walden.text.ranges')], a={start}, b={end};
            if (!d || d.id!=="{snapshot}" || b<=a || document.designMode==='on') return 0;
            const checked=new Set();
            function visible(n) {{
                if (!n.isConnected || n.ownerDocument!==document || !n.parentElement) return false;
                let depth=0;
                for (let e=n.parentElement; e; e=e.parentElement) {{
                    if (checked.has(e)) return true;
                    if (++depth>65 || e.matches('form,input,textarea,select,option,button,script,style,template,noscript,iframe,object,embed,canvas,video,audio,svg,[contenteditable],[hidden],[inert],[aria-hidden="true"],[role="textbox"]')) return false;
                    const style=getComputedStyle(e);
                    if (style.display==='none' || style.visibility!=='visible' || style.opacity==='0') return false;
                    checked.add(e);
                    if (e===document.body) return true;
                }}
                return false;
            }}
            let first=null,last=null;
            for (const span of d.spans) {{
                const [n,i,j]=span;
                if (j<=a) continue;
                if (i>=b) break;
                if (!visible(n)) return 0;
                if (a>=i && a<j) first=span;
                if (b>i && b<=j) last=span;
            }}
            if (!first || !last) return 0;
            const range=document.createRange();
            range.setStart(first[0],a-first[1]);
            range.setEnd(last[0],b-last[1]);
            if (range.collapsed || range.toString()!==d.text.slice(a,b)) return 0;
            const element=first[0].parentElement;
            element.scrollIntoView({{block:'center',inline:'nearest'}});
            if (typeof range.getBoundingClientRect==='function') {{
                const box=range.getBoundingClientRect();
                if (box.height && (box.top<0 || box.bottom>innerHeight)) window.scrollBy(0,box.top-innerHeight/2);
            }}
            const sel=window.getSelection();
            if (!sel || (sel.rangeCount && !sel.isCollapsed && sel.getRangeAt(0)!==d.range)) return 2;
            sel.removeAllRanges();
            sel.addRange(range);
            d.range=range;
            return 1;
        }})()"#
        );
        let now_ns = model::clock_ns();
        self.query(script, move |id, generation, value| {
            let result = match value {
                JSValue::Number(1.) => 1,
                JSValue::Number(2.) => 2,
                _ => 0,
            };
            Wake::Located(
                model::locate::Event {
                    kind: 119,
                    id,
                    generation,
                    ticket,
                    result,
                    // Mesma regra da sonda acima: a hora é a do pedido.
                    now_ns,
                    ..Default::default()
                },
                String::new(),
            )
        });
    }

    pub fn clear_locate(&self, snapshot: u64) {
        self.script(format!(
            r#"(() => {{
            const key=Symbol.for('walden.text.ranges'), d=document[key];
            if (!d || d.id!=="{snapshot}") return;
            delete document[key];
            const s=window.getSelection();
            if (d.range && s && s.rangeCount===1 && s.getRangeAt(0)===d.range) s.removeAllRanges();
        }})()"#
        ));
    }
}
