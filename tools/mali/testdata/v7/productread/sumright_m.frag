precision mediump float;
uniform vec2 e;
uniform float k;
uniform mat2 m;
varying vec2 fpos;
void main() {
    vec2 t = e * k + m * fpos;
    gl_FragColor = vec4(fpos.x * k + length(fract(t)));
}
