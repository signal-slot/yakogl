precision mediump float;
varying highp vec4 v;
uniform vec4 u;
uniform highp vec4 h;
uniform mat2 m2;
void main() {
float t = length(u.yxw - vec3(v.x * v.x));
gl_FragColor = vec4(reflect(mix(v.zzz, vec3(t), v.x) * h.wzy, refract(h.wzy, normalize(v.zwy), h.w)), 0.0);
}
