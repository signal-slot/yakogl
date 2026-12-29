precision highp float;
varying highp vec4 v;
uniform highp vec4 h;
vec3 f() {
return (v * h).yzx;
}
void main() {
gl_FragColor = vec4(reflect(h.xyz, f()), 0.0);
}
