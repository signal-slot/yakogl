precision highp float;
varying highp vec4 v;
uniform highp vec4 h;
vec4 f() {
return (v * h).wzyx;
}
void main() {
gl_FragColor = clamp(f(), vec4(0.1), vec4(0.9));
}
