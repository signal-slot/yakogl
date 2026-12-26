attribute highp vec4 a_position;
attribute lowp mat3 a_mat3;
varying lowp mat3 v_mat3;

void main (void)
{
    gl_Position = a_position;
    v_mat3 = a_mat3;
}
