precision mediump float;
varying highp vec4 v;
varying mediump vec4 w;
uniform mediump mat4 m4;
uniform mediump mat4 n4;
void main() {
    vec4 o = v;
    if ((n4 * w.xyzw).x > (m4 * w.yyzw).y && (n4 * w.zyzw).z > (m4 * w.wyzw).w && (n4 * w.xzzw).x > (m4 * w.yzzw).y && (n4 * w.zzzw).z > (m4 * w.wzzw).w && (n4 * w.xwzw).x > (m4 * w.ywzw).y && (n4 * w.zwzw).z > (m4 * w.wwzw).w && (n4 * w.xxzw).x > (m4 * w.yxzw).y && (n4 * w.zxzw).z > (m4 * w.wxzw).w && (n4 * w.xyww).x > (m4 * w.yyww).y && (n4 * w.zyww).z > (m4 * w.wyww).w) o = w;
    gl_FragColor = o;
}
