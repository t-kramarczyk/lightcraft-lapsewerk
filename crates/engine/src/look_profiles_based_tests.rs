//! Lapsewerk patch: profile XMP files that build on a camera profile with a hue/saturation/value table
//! ([`super::read_based_xmp`]). Synthetic files of our own numbers.

use super::read_based_xmp;

const ID: &str = "00112233445566778899AABBCCDDEEFF";

fn based_xmp(table: Option<&str>, base: Option<&str>) -> String {
    let table = table.map(|t| format!(r#"crs:LookTable="{ID}" crs:Table_{ID}="{t}""#)).unwrap_or_default();
    let base = base.map(|b| format!(r#"crs:CameraProfile="{b}""#)).unwrap_or_default();
    format!(
        r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
 <rdf:Description rdf:about="" xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/"
   crs:PresetType="Look" crs:UUID="0F0F0F0F0F0F0F0F0F0F0F0F0F0F0F0F" crs:SupportsAmount="False"
   crs:Version="10.3" crs:ProcessVersion="10.0" crs:ConvertToGrayscale="False" {base} {table} crs:HasSettings="True">
  <crs:Name><rdf:Alt><rdf:li xml:lang="x-default">Test Colour</rdf:li></rdf:Alt></crs:Name>
  <crs:ToneCurvePV2012><rdf:Seq><rdf:li>0, 0</rdf:li><rdf:li>64, 48</rdf:li><rdf:li>192, 208</rdf:li><rdf:li>255, 255</rdf:li></rdf:Seq></crs:ToneCurvePV2012>
 </rdf:Description></rdf:RDF></x:xmpmeta>"#
    )
}

#[test]
fn a_profile_on_a_camera_profile_brings_its_base_its_table_and_its_curve() {
    let table = lightcraft_pipeline::color_table::look_table::encode::table([4, 3, 2], |v, _, _| [5.0 * v as f32, 0.9, 1.0], 0);
    let b = read_based_xmp("Test Colour.xmp", based_xmp(Some(&table), Some("Base Standard")).as_bytes()).unwrap().unwrap();
    assert_eq!(b.look.name, "Test Colour");
    assert_eq!(b.base_profile.as_deref(), Some("Base Standard"));
    let t = b.look_table.unwrap().unwrap();
    assert_eq!((t.hue_divisions, t.sat_divisions, t.val_divisions), (4, 3, 2));
    // its settings: a point curve that the look puts in a photo without one of its own
    let d = lightcraft_develop::DevelopSettings::default().merged(&b.look.info.settings).unwrap();
    let look = lightcraft_pipeline::profiles::Look::new(&d, b.look.info.supports_amount);
    let mut s = lightcraft_develop::DevelopSettings::default();
    assert!(look.apply_to(&mut s, 1.0));
    assert_ne!(s.curve.master, lightcraft_develop::DevelopSettings::default().curve.master);
}

#[test]
fn a_profile_without_a_base_or_table_says_so_and_a_preset_is_none() {
    let b = read_based_xmp("x.xmp", based_xmp(None, None).as_bytes()).unwrap().unwrap();
    assert!(b.base_profile.is_none() && b.look_table.is_none());
    let broken = read_based_xmp("x.xmp", based_xmp(Some("~~~~~"), Some("Base Standard")).as_bytes()).unwrap().unwrap();
    assert!(broken.look_table.unwrap().is_err());
    let preset = based_xmp(None, None).replace(r#"crs:PresetType="Look""#, r#"crs:PresetType="Normal""#);
    assert!(read_based_xmp("x.xmp", preset.as_bytes()).unwrap().is_none());
}
