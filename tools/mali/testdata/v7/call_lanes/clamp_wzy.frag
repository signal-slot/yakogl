precision highp float;
varying highp vec4 v;
uniform highp vec4 h;
vec3 f() {
return (v * h).wzy;
}
void main() {
gl_FragColor = vec4(clamp(f(), vec3(0.1), vec3(0.9)), 0.0);
}
