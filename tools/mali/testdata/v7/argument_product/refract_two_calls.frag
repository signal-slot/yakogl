precision mediump float;
varying highp vec4 v;
varying mediump vec4 w;
uniform vec4 u;
uniform highp vec4 h;
uniform int n;
uniform bool q;
uniform mat2 m2;
uniform mat3 m3;
vec4 r = vec4(0.0);
void main() {
vec2 t0 = m2 * (w.zx + u.xy);
gl_FragColor = vec4(v.y, refract(normalize(v.zz), normalize(abs(t0)), h.w), 0.25);
}
