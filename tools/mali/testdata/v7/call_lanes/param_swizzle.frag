precision highp float;
varying highp vec4 v;
uniform highp vec4 h;
vec3 f(vec3 p) {
return clamp(p.yzx, vec3(0.1), vec3(0.9)) * 0.5;
}
void main() {
gl_FragColor = vec4(f((v * h).wzy), 0.0);
}
