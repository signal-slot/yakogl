precision highp float;
varying highp vec4 v;
uniform highp vec4 h;
vec3 f(out vec3 p) {
p = (v * h).wzy;
return p.zxy;
}
void main() {
vec3 t;
gl_FragColor = vec4(clamp(f(t), vec3(0.1), vec3(0.9)) + t, 0.0);
}
