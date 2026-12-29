precision highp float;
varying highp vec4 v;
uniform highp vec4 h;
vec3 f(inout vec3 p) {
p = p * 0.5;
return clamp(p.zxy, vec3(0.1), vec3(0.9));
}
void main() {
vec3 t = (v * h).wzy;
vec3 q = f(t);
gl_FragColor = vec4(q + normalize(t.yzx), 0.0);
}
