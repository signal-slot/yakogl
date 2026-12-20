varying lowp mat2 v_mat2;
uniform lowp mat2 u_in1;

void main (void)
{
    lowp mat2 res = matrixCompMult(v_mat2, u_in1);
    gl_FragColor = vec4(res[0][0], res[1][0], res[0][1]+res[1][1], 1.0);
}
