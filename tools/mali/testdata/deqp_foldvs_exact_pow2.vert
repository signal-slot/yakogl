attribute highp vec4 a_position;
attribute highp vec4 a_in0;
varying mediump vec4 v_color;
invariant gl_Position;

void main()
{
    gl_Position = vec4(pow(a_position.x, 2.0), a_position.yzw);
    v_color = a_in0;
}
