precision highp float;
varying highp vec4 v;
uniform highp vec4 h;
vec3 f(vec3 p) {
return p.zxy;
}
void main() {
gl_FragColor = vec4(clamp(f(v.xyz * h.xyz), vec3(0.1), vec3(0.9)), 0.0);
}
