precision highp float;
varying highp vec4 v;
uniform highp vec4 h;
float f() {
return (v * h).w;
}
void main() {
gl_FragColor = vec4(clamp(f(), 0.1, 0.9));
}
