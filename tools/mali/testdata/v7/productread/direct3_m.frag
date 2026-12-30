precision mediump float;
uniform vec3 e;
uniform vec3 g;
uniform float k;
uniform mat3 m;
varying vec3 fpos;
void main() {
    float r = 0.0;
    r += fpos.x * k + dot(faceforward((m * fpos), e, g), e);
    gl_FragColor = vec4(r);
}
