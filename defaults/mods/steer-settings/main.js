// Steer settings (placeholder until its milestone).
import { View, div } from "gpui-kit";
import { theme } from "herdr";
export default class Placeholder extends View {
  render() { const t = theme(); return div().p(24).text_color(t.muted).child("settings"); }
}
