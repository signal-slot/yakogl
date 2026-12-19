attribute vec4 a_pos;
attribute vec4 a_x;
varying mediump vec4 x;
void main(void)
{
    x = a_x;
    gl_Position = a_pos;
}
