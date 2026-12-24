#version 100
precision mediump float;
varying vec4 v;
uniform sampler2D s;
/* the if keeps its two look-ups (no select) and b becomes a phi of true
 * and false, which nir_opt_if's phi flags fold on Valhall and not below
 * arch 9 (bifrost_nir.c:259-265) */
void main() {
  bool b;
  vec4 c = vec4(0.0);
  if (v.x > 0.5) {
    c = texture2D(s, v.xy);
    c += texture2D(s, v.zw);
    b = true;
  } else {
    b = false;
  }
  if (b)
    c *= 2.0;
  gl_FragColor = c;
}
