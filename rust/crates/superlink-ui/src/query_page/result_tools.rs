use super::*;
use std::cmp::Ordering;

fn compare(a: Option<&Value>, b: Option<&Value>) -> Ordering {
    let rank = |v: Option<&Value>| match v {
        None | Some(Value::Null) => 0,
        Some(Value::Bool(_)) => 1,
        Some(Value::Number(_)) => 2,
        Some(Value::String(_)) => 3,
        _ => 4,
    };
    match (a, b) {
        (Some(Value::Number(x)), Some(Value::Number(y))) => {
            if let (Some(a), Some(b)) = (x.as_u64(), y.as_u64()) {
                return a.cmp(&b);
            }
            if let (Some(a), Some(b)) = (x.as_i64(), y.as_i64()) {
                return a.cmp(&b);
            }
            x.as_f64()
                .partial_cmp(&y.as_f64())
                .unwrap_or(Ordering::Equal)
        }
        (Some(Value::String(x)), Some(Value::String(y))) => x.cmp(y),
        (Some(Value::Bool(x)), Some(Value::Bool(y))) => x.cmp(y),
        _ => rank(a).cmp(&rank(b)),
    }
}

fn stats(data: &ResultSet, column: usize) -> String {
    let mut nulls = 0;
    let mut numeric = 0;
    let mut sum = 0.;
    let mut min = f64::INFINITY;
    let mut max = f64::NEG_INFINITY;
    for row in &data.rows {
        let value = row.get(column).unwrap_or(&Value::Null);
        if value.is_null() {
            nulls += 1
        }
        if let Some(number) = value.as_f64() {
            numeric += 1;
            min = min.min(number);
            max = max.max(number);
            sum += number;
        }
    }
    let mut result = format!("已加载 {} 行 · NULL {nulls}", data.rows.len());
    if numeric > 0 {
        result += &format!(" · 数值 {numeric} · 最小 {min} · 最大 {max}");
        if sum.is_finite() {
            result += &format!(" · 合计 {sum} · 均值 {:.4}", sum / numeric as f64);
        }
    }
    result
}

impl QueryPage {
    pub(super) fn select_result(&mut self, index: usize) {
        if index != self.selected_result
            && index <= self.other_results.len()
            && let Some(current) = self.result.take()
        {
            self.other_results.insert(self.selected_result, current);
            self.result = Some(self.other_results.remove(index));
            self.selected_result = index;
            self.display_page = 0;
            self.column_page = 0;
            self.inspected = None;
            self.column_widths.clear();
            self.result_horizontal = Default::default();
            self.result_vertical = Default::default();
        }
    }

    fn sort_loaded(&mut self, column: usize, desc: bool, cx: &mut Context<Self>) {
        if self.running {
            self.status = "请等待查询完成".into();
            cx.notify();
            return;
        }

        let Some(set) = self.result.as_mut() else {
            return;
        };
        set.rows.sort_by(|a, b| {
            let cmp = compare(a.get(column), b.get(column));
            if desc { cmp.reverse() } else { cmp }
        });
        self.display_page = 0;
        self.inspected = None;
        self.result_vertical = Default::default();
        self.status = format!(
            "已按 {} {} · 仅排序已加载结果，导出当前结果沿用此顺序",
            set.columns[column].name,
            if desc { "降序" } else { "升序" }
        )
        .into();
        cx.notify();
    }

    pub(super) fn cell_tools(&self, row: usize, column: usize, cx: &Context<Self>) -> AnyElement {
        let theme = self.theme;
        div().flex().gap_2().children(["升序","降序","列统计","复制行 JSON"].into_iter().map(|label|{
            div().id(label).cursor_pointer().text_color(theme.accent).child(label)
            .on_click(cx.listener(move|this,_,_,cx|{
                let Some(set)=this.result.as_ref()else{return};
                let Some(values)=set.rows.get(row)else{return};
                let Some(col)=set.columns.get(column)else{return};
                match label{
                    "列统计"=>this.status=format!("{} · {}",col.name,stats(set,column)).into(),
                    "复制行 JSON"=>{
                        let mut map=serde_json::Map::new();
                        for (field,value) in set.columns.iter().zip(values){
                            if map.insert(field.name.clone(),value.clone()).is_some(){
                                this.status="存在同名字段，请为字段指定唯一别名后再复制 JSON".into();
                                cx.notify();return
                            }
                        }
                        let text=Value::Object(map).to_string();
                        if text.len()>1<<20{this.status="此行超过 1 MiB，请使用导出".into()}
                        else{
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
                            this.status="已复制完整行 JSON".into();
                        }
                    }
                    _=>this.sort_loaded(column,label=="降序",cx),
                }
                cx.notify();
            }))
        })).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn typed_comparison_and_stats() {
        assert_eq!(
            compare(Some(&json!(11)), Some(&json!(2))),
            Ordering::Greater
        );
        assert_eq!(
            compare(
                Some(&json!(9007199254740993u64)),
                Some(&json!(9007199254740992u64))
            ),
            Ordering::Greater
        );
        let set = ResultSet {
            rows: vec![vec![json!(2)], vec![Value::Null], vec![json!(4)]],
            ..Default::default()
        };
        let s = stats(&set, 0);
        assert!(s.contains("NULL 1") && s.contains("均值 3.0000"));
    }
}
