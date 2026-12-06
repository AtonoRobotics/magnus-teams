//! A magnus-ui chart as a native Office chart (DrawingML): a part of its
//! own that Word draws, restyles and resizes like a chart made in Word. The
//! numbers are written into the chart itself, so it needs no workbook.
use super::{xml, HEAD, REL};
use serde_json::Value;

pub const CHART_TYPE: &str = "application/vnd.openxmlformats-officedocument.drawingml.chart+xml";
const C: &str = "http://schemas.openxmlformats.org/drawingml/2006/chart";
const A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
/// The most points one series draws.
const MAX_CHART_POINTS: usize = 500;
/// The colours series are drawn in, in order.
const SERIES_COLORS: [&str; 6] = ["2563EB", "F59E0B", "10B981", "EF4444", "8B5CF6", "64748B"];

/// A chart's kind, its category labels and its named series.
pub struct Chart {
    pub bar: bool,
    pub title: String,
    pub labels: Vec<String>,
    pub series: Vec<(String, Vec<f64>)>,
}

fn words(v: &Value) -> Option<String> {
    v.as_str().map(String::from).or_else(|| v.as_number().map(ToString::to_string))
}

fn numbers(v: &Value) -> Vec<f64> {
    v.as_array().map_or(vec![], |a| a.iter().take(MAX_CHART_POINTS).map(|n| n.as_f64().unwrap_or(0.0)).collect())
}

impl Chart {
    /// The chart a compiled `bar_chart` or `line_chart` component draws, if
    /// it is one and has something to draw.
    pub fn of(c: &Value) -> Option<Chart> {
        let bar = match c["type"].as_str()? {
            "bar_chart" => true,
            "line_chart" => false,
            _ => return None,
        };
        let labels: Vec<String> = c["labels"].as_array().map_or(vec![], |a| a.iter().take(MAX_CHART_POINTS).filter_map(words).collect());
        let unit = c["unit"].as_str().map(|u| format!(" ({u})")).unwrap_or_default();
        let series: Vec<(String, Vec<f64>)> = if bar {
            vec![(format!("{}{unit}", c["title"].as_str().unwrap_or("Values")), numbers(&c["values"]))]
        } else {
            c["series"].as_array().map_or(vec![], |a| a.iter().map(|s| (s["name"].as_str().unwrap_or("Series").to_string(), numbers(&s["values"]))).collect())
        };
        let series: Vec<_> = series.into_iter().filter(|(_, v)| !v.is_empty()).collect();
        (!series.is_empty()).then(|| Chart { bar, title: c["title"].as_str().unwrap_or_default().to_string(), labels, series })
    }

    /// The chart part's XML.
    pub fn xml(&self) -> String {
        let points = self.series.iter().map(|(_, v)| v.len()).max().unwrap_or(0);
        let cats: String =
            (0..points).map(|i| format!(r#"<c:pt idx="{i}"><c:v>{}</c:v></c:pt>"#, xml(&self.labels.get(i).cloned().unwrap_or_else(|| (i + 1).to_string())))).collect();
        let series: String = self
            .series
            .iter()
            .enumerate()
            .map(|(n, (name, values))| {
                let color = SERIES_COLORS[n % SERIES_COLORS.len()];
                let fill = if self.bar {
                    format!(r#"<c:spPr><a:solidFill><a:srgbClr val="{color}"/></a:solidFill></c:spPr><c:invertIfNegative val="0"/>"#)
                } else {
                    format!(r#"<c:spPr><a:ln w="28575" cap="rnd"><a:solidFill><a:srgbClr val="{color}"/></a:solidFill></a:ln></c:spPr><c:marker><c:symbol val="none"/></c:marker>"#)
                };
                let vals: String = values.iter().enumerate().map(|(i, v)| format!(r#"<c:pt idx="{i}"><c:v>{v}</c:v></c:pt>"#)).collect();
                let smooth = if self.bar { "" } else { r#"<c:smooth val="0"/>"# };
                format!(
                    r#"<c:ser><c:idx val="{n}"/><c:order val="{n}"/><c:tx><c:v>{}</c:v></c:tx>{fill}<c:cat><c:strLit><c:ptCount val="{points}"/>{cats}</c:strLit></c:cat><c:val><c:numLit><c:formatCode>General</c:formatCode><c:ptCount val="{}"/>{vals}</c:numLit></c:val>{smooth}</c:ser>"#,
                    xml(name),
                    values.len()
                )
            })
            .collect();
        let plot = if self.bar {
            format!(
                r#"<c:barChart><c:barDir val="col"/><c:grouping val="clustered"/><c:varyColors val="0"/>{series}<c:gapWidth val="80"/><c:axId val="1"/><c:axId val="2"/></c:barChart>"#
            )
        } else {
            format!(r#"<c:lineChart><c:grouping val="standard"/><c:varyColors val="0"/>{series}<c:marker val="1"/><c:axId val="1"/><c:axId val="2"/></c:lineChart>"#)
        };
        let title = if self.title.is_empty() {
            r#"<c:autoTitleDeleted val="1"/>"#.to_string()
        } else {
            format!(
                r#"<c:title><c:tx><c:rich><a:bodyPr/><a:p><a:pPr><a:defRPr sz="1400" b="1"/></a:pPr><a:r><a:rPr lang="en-US" sz="1400" b="1"/><a:t>{}</a:t></a:r></a:p></c:rich></c:tx><c:overlay val="0"/></c:title><c:autoTitleDeleted val="0"/>"#,
                xml(&self.title)
            )
        };
        let legend = if self.series.len() > 1 { r#"<c:legend><c:legendPos val="b"/><c:overlay val="0"/></c:legend>"# } else { "" };
        let grid = r#"<c:majorGridlines><c:spPr><a:ln w="6350"><a:solidFill><a:srgbClr val="E2E8F0"/></a:solidFill></a:ln></c:spPr></c:majorGridlines>"#;
        format!(
            r#"{HEAD}<c:chartSpace xmlns:c="{C}" xmlns:a="{A}" xmlns:r="{REL}"><c:roundedCorners val="0"/><c:chart>{title}<c:plotArea><c:layout/>{plot}<c:catAx><c:axId val="1"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="b"/><c:numFmt formatCode="General" sourceLinked="0"/><c:tickLblPos val="nextTo"/><c:crossAx val="2"/><c:crosses val="autoZero"/><c:auto val="1"/><c:lblAlgn val="ctr"/><c:lblOffset val="100"/></c:catAx><c:valAx><c:axId val="2"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="l"/>{grid}<c:numFmt formatCode="General" sourceLinked="0"/><c:tickLblPos val="nextTo"/><c:crossAx val="1"/><c:crosses val="autoZero"/><c:crossBetween val="between"/></c:valAx></c:plotArea>{legend}<c:plotVisOnly val="1"/><c:dispBlanksAs val="gap"/></c:chart></c:chartSpace>"#
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_bar_chart_and_a_line_chart_become_office_charts() {
        let bar = Chart::of(&json!({"type": "bar_chart", "title": "Loads <week>", "labels": ["North", "South"], "values": [10, 20.5], "unit": "t"})).unwrap();
        let x = bar.xml();
        assert!(x.contains("<c:barChart>") && x.contains("Loads &lt;week&gt;"), "{x}");
        assert!(x.contains(r#"<c:pt idx="1"><c:v>South</c:v>"#) && x.contains(r#"<c:pt idx="1"><c:v>20.5</c:v>"#), "{x}");
        let line = Chart::of(&json!({"type": "line_chart", "labels": ["Jan", "Feb"], "series": [{"name": "A", "values": [1, 2]}, {"name": "B", "values": [3, 4]}]})).unwrap();
        let x = line.xml();
        assert!(x.contains("<c:lineChart>") && x.contains("<c:legend>") && x.matches("<c:ser>").count() == 2, "{x}");
        assert!(Chart::of(&json!({"type": "stat", "value": 3})).is_none());
        assert!(Chart::of(&json!({"type": "bar_chart", "labels": ["a"]})).is_none(), "a chart with no numbers draws nothing");
    }
}
