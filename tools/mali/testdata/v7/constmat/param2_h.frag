precision highp float;
varying vec4 v;
vec2 f(vec2 a) { return a * 0.5; }
void main() {
    gl_FragColor = v * vec4(f(mat2(0.8,0.6,-0.6,0.8) * vec2(1.0,2.0) + vec2(0.5)), f(mat2(0.8,0.6,-0.6,0.8) * vec2(1.0,2.0) + vec2(0.5)));
}
