precision mediump float;
varying highp vec4 v;
uniform vec4 u;
uniform highp vec4 h;
uniform mat2 m2;
void main() {
vec2 t = m2 * (v.xx + v.yy);
vec2 s = m2 * (h.ww + v.zz);
gl_FragColor = vec4(faceforward(t, u.xx, v.zx), smoothstep(vec2(-0.5), vec2(1.5), s));
}
