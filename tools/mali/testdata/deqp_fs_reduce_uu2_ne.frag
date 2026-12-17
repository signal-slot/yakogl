precision mediump float;
varying mediump vec4 v;
uniform mediump vec2 u; uniform mediump vec2 w;
void main(){
 gl_FragColor = vec4(0.0, 0.0, 0.0, 1.0);
 if (u != w) gl_FragColor.x = 1.0;
}
