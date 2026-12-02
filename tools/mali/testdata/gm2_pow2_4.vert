attribute vec3 pos;
attribute mediump float wgt;
uniform mat4 mvp;
uniform vec3 col;
varying vec3 vd;
void main()
{
    vd = col * pow(wgt, 2.0);
    gl_Position = mvp * vec4(pos, 1.0);
}
