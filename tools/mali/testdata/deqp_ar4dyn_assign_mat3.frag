varying highp mat3 v_mat3;
uniform highp mat3 u_in1;

void main (void)
{
    highp mat3 tmpValue = v_mat3;
    tmpValue /= u_in1;
    highp mat3 res = tmpValue;
    gl_FragColor = vec4(res[0]+res[1]+res[2], 1.0);
}
