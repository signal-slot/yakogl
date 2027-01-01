precision mediump float;
varying mediump vec2 v2;
uniform highp float kh;
void main() {
    gl_FragColor = vec4(kh, v2, 1.0);
}
