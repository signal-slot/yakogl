precision highp float;
varying highp vec4 v;
uniform highp vec4 h;
vec2 f() {
return (v * h).wy;
}
void main() {
gl_FragColor = vec4(clamp(f(), vec2(0.1), vec2(0.9)), 0.0, 1.0);
}
