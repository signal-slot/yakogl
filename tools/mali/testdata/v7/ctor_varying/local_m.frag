precision mediump float;
varying mediump vec3 vm;
varying highp vec4 vh;
uniform highp float kh;
void main() {
    highp vec4 l = vec4(kh, vm);
    l.x = vh.x;
    gl_FragColor = l;
}
