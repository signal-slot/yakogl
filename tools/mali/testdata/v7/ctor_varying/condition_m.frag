precision mediump float;
varying mediump vec3 vm;
varying highp vec4 vh;
uniform highp float kh;
uniform highp vec4 uh;
void main() {
    gl_FragColor = vh;
    if (dot(vec4(kh, vm), uh) > 0.5) gl_FragColor = uh;
}
