precision highp float;
varying highp vec4 v;
uniform highp vec4 h;
vec3 f() {
return (v * h).wzy;
}
void main() {
gl_FragColor = vec4(reflect(f(), h.xyz), 0.0);
}
