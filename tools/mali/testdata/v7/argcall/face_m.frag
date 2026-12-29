precision mediump float;
uniform vec2 e;
uniform vec2 g;
uniform float k;
varying vec2 fpos;
void main() {
    vec2 t = fpos * k;
    gl_FragColor = vec4(fpos.y * k + faceforward(e, g, max(t, 0.0)).x);
}
