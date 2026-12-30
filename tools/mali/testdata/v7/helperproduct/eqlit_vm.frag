precision highp float;
varying vec4 v;
uniform mat2 m;
vec2 f(vec2 t) { return vec2(0.25, 4.0) * m + t; }
void main() {
    gl_FragColor = vec4(f(vec2(0.25, 4.0).yx), 0.0, 1.0);
}
