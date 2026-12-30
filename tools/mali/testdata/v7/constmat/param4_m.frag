precision mediump float;
varying vec4 v;
vec4 f(vec4 a) { return a * 0.5; }
void main() {
    gl_FragColor = v * f(mat4(1.0,0.0,0.0,0.0, 0.0,0.8,0.6,0.0, 0.0,-0.6,0.8,0.0, 0.1,0.2,0.3,1.0) * vec4(1.0,2.0,3.0,1.0));
}
