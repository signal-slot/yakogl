attribute highp vec4 a_pos;
varying mediump vec4 v_c;
void main()
{
    v_c = a_pos * 0.5;
    gl_Position = a_pos;
}
