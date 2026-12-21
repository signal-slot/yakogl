varying lowp mat4 v_mat4;
uniform lowp mat4 u_in1;

void main (void)
{
    lowp mat4 res = matrixCompMult(v_mat4, u_in1);
    gl_FragColor = vec4(res[0].xyz+res[1].yzw+res[2].zwx+res[3].wxy, 1.0);
}
