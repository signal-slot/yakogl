precision highp float;
uniform vec2 e;
uniform float k;
uniform mat2 m;
varying vec2 fpos;
void main() {
    gl_FragColor = vec4(fpos.x * k + dot(faceforward(m * fpos, e, fpos), e));
}
